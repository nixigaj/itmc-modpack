use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone)]
pub struct PrismInstance {
    pub dir: PathBuf,
    pub mc_dir: PathBuf,
    pub display_name: String,
    pub pack_version: Option<String>,
    pub is_itmc: bool,
    pub modified: Option<SystemTime>,
}

impl PrismInstance {
    pub fn label(&self) -> String {
        match &self.pack_version {
            Some(ver) => format!("{}  [v{}]", self.display_name, ver),
            None => self.display_name.clone(),
        }
    }
}

/// Auto-discover PrismLauncher root directories across Linux (native + Flatpak + portable),
/// Windows, and macOS.
pub fn discover_prism_roots() -> Vec<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    if let Some(home) = dirs::home_dir() {
        // Linux native
        candidates.push(home.join(".local/share/PrismLauncher"));
        // Linux Flatpak
        candidates.push(home.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"));
        // macOS
        candidates.push(home.join("Library/Application Support/PrismLauncher"));
    }

    if let Some(data_dir) = dirs::data_dir() {
        // Windows %APPDATA%\PrismLauncher or XDG_DATA_HOME/PrismLauncher
        candidates.push(data_dir.join("PrismLauncher"));
    }

    // Portable PrismLauncher next to executable or in current working dir (.toolchains/prismlauncher)
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(".toolchains/prismlauncher"));
        candidates.push(cwd.join("prismlauncher"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            candidates.push(parent.join("PrismLauncher"));
            candidates.push(parent.join(".toolchains/prismlauncher"));
        }
    }

    let mut seen = Vec::new();
    for path in candidates {
        if path.join("instances").is_dir() {
            let canon = fs::canonicalize(&path).unwrap_or(path);
            if !seen.contains(&canon) {
                seen.push(canon);
            }
        }
    }
    seen
}

/// Normalize a user-picked directory: accepts either the PrismLauncher root (containing `instances/`)
/// or the `instances/` directory itself.
pub fn resolve_instances_dir(root: &Path) -> Option<PathBuf> {
    if root.join("instances").is_dir() {
        Some(root.join("instances"))
    } else if root.file_name().and_then(|s| s.to_str()) == Some("instances") && root.is_dir() {
        Some(root.to_path_buf())
    } else {
        None
    }
}

pub fn scan_instances(prism_root: &Path) -> Vec<PrismInstance> {
    let Some(instances_dir) = resolve_instances_dir(prism_root) else {
        return Vec::new();
    };

    let Ok(entries) = fs::read_dir(&instances_dir) else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        if folder_name.starts_with('.') {
            continue;
        }

        // Match PrismLauncher's gameRoot() priority (.minecraft first), but if both exist
        // prefer whichever actually holds game files (options.txt or mods/).
        let dot_mc = dir.join(".minecraft");
        let plain_mc = dir.join("minecraft");
        let mc_dir = match (dot_mc.is_dir(), plain_mc.is_dir()) {
            (true, false) => dot_mc,
            (false, true) => plain_mc,
            (true, true) => {
                let dot_has_data = dot_mc.join("options.txt").is_file() || dot_mc.join("mods").is_dir();
                let plain_has_data = plain_mc.join("options.txt").is_file() || plain_mc.join("mods").is_dir();
                if dot_has_data || !plain_has_data {
                    dot_mc
                } else {
                    plain_mc
                }
            }
            (false, false) => continue,
        };

        let cfg = parse_ini_flat(&dir.join("instance.cfg"));
        let display_name = cfg
            .get("name")
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| folder_name.clone());
        let notes = cfg.get("notes").cloned().unwrap_or_default();
        let icon_key = cfg.get("iconKey").cloned().unwrap_or_default();

        let (pack_name, pack_version) = parse_bcc(&mc_dir.join("config/bcc-common.toml"));

        let haystack = format!(
            "{} {} {} {} {}",
            folder_name,
            display_name,
            notes,
            icon_key,
            pack_name.as_deref().unwrap_or("")
        )
        .to_lowercase();
        let is_itmc = haystack.contains("itmc");

        let modified = fs::metadata(&dir).and_then(|m| m.modified()).ok();

        list.push(PrismInstance {
            dir,
            mc_dir,
            display_name,
            pack_version,
            is_itmc,
            modified,
        });
    }

    // Sort newest first so index 0 is newest target and index 1 is previous source:
    // ITMC instances first -> highest semver pack_version -> most recently modified -> name
    list.sort_by(|a, b| {
        b.is_itmc
            .cmp(&a.is_itmc)
            .then_with(|| parse_semver_opt(b.pack_version.as_deref()).cmp(&parse_semver_opt(a.pack_version.as_deref())))
            .then_with(|| b.modified.cmp(&a.modified))
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
    });

    list
}

fn parse_semver_opt(v: Option<&str>) -> Option<(u64, u64, u64)> {
    let s = v?.trim().trim_start_matches('v');
    let mut parts = s.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch_str = parts.next().unwrap_or("0");
    let patch_num: String = patch_str.chars().take_while(|c| c.is_ascii_digit()).collect();
    let patch = patch_num.parse().ok().unwrap_or(0);
    Some((major, minor, patch))
}

pub fn parse_ini_flat(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(content) = fs::read_to_string(path) else {
        return map;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    map
}

fn parse_bcc(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(content) = fs::read_to_string(path) else {
        return (None, None);
    };
    let mut name = None;
    let mut version = None;
    for line in content.lines() {
        let t = line.trim();
        if let Some(v) = t.strip_prefix("modpackName") {
            if let Some((_, rhs)) = v.split_once('=') {
                name = Some(rhs.trim().trim_matches('"').to_string());
            }
        } else if let Some(v) = t.strip_prefix("modpackVersion") {
            if let Some((_, rhs)) = v.split_once('=') {
                version = Some(rhs.trim().trim_matches('"').to_string());
            }
        }
    }
    (name, version)
}
