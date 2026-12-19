use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use chrono::Local;
use walkdir::WalkDir;

use crate::prism::{parse_ini_flat, PrismInstance};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryKind {
    OptionsTxt,
    JourneyMap,
    DistantHorizonsConfig,
    DistantHorizonsCache,
    ShadersAndIris,
    ClientPerfConfigs,
    ClientUiConfigs,
    InstanceJavaMemory,
    ServersDat,
    Screenshots,
    ResourcePacks,
    SingleplayerSaves,
}

#[derive(Debug, Clone)]
pub struct MigrationItem {
    pub kind: CategoryKind,
    pub title: &'static str,
    pub description: &'static str,
    pub enabled: bool,
    pub available: bool,
    pub file_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum ProgressEvent {
    Log(String),
    Progress(f32),
    Done(Result<MigrationSummary, String>),
}

#[derive(Debug, Clone)]
pub struct MigrationSummary {
    pub files_copied: usize,
    pub bytes_copied: u64,
    pub backup_dir: Option<PathBuf>,
}

const KEYBIND_AND_OPTION_FILES: &[&str] = &[
    "options.txt",
    "keybind_bundles.json",
    "config/keybindbundles-client.toml",
];

const CLIENT_PERF_CONFIGS: &[&str] = &[
    "config/sodium-options.json",
    "config/sodium-extra-options.json",
    "config/sodium-extra.properties",
    "config/entityculling.json",
    "config/immediatelyfast.json",
    "config/iris.properties",
];

const CLIENT_UI_FILES: &[&str] = &[
    "config/jei/bookmarks.json",
    "config/jei/jei-client.ini",
    "local/ftbchunks-client.snbt",
    "local/ftblibrary-client.snbt",
    "config/ftbchunks-client.snbt",
    "config/mousetweaks.cfg",
    "config/invtweaks-client.toml",
];

const INSTANCE_CFG_KEYS: &[&str] = &[
    "MaxMemAlloc",
    "MinMemAlloc",
    "OverrideMemory",
    "JavaPath",
    "OverrideJavaLocation",
    "JavaTimestamp",
    "JavaArchitecture",
    "JavaRealArchitecture",
    "JavaVersion",
    "JavaVendor",
];

pub fn default_items() -> Vec<MigrationItem> {
    vec![
        MigrationItem {
            kind: CategoryKind::OptionsTxt,
            title: "Video, Audio & Keybinds",
            description: "options.txt, keybind_bundles.json & KeyBind Bundles config (all keybinds, FOV, audio, GUI scale)",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::JourneyMap,
            title: "JourneyMap (Waypoints & Explored Map)",
            description: "journeymap/ (all waypoints, death markers, and explored chunks)",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::ShadersAndIris,
            title: "Iris & Shaders",
            description: "config/iris.properties, shader .txt configs, and extra user shaderpacks",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::DistantHorizonsConfig,
            title: "Distant Horizons Settings",
            description: "config/DistantHorizons.toml (your DH toggle, quality & render distance)",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::DistantHorizonsCache,
            title: "Distant Horizons LOD Cache",
            description: "Distant_Horizons_server_data/ (cached distant terrain so it doesn't re-stream)",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::ClientPerfConfigs,
            title: "Sodium & Client Graphics Configs",
            description: "Sodium, Sodium Extra, EntityCulling & ImmediatelyFast client settings",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::ClientUiConfigs,
            title: "JEI Bookmarks, FTB Minimap & QoL Configs",
            description: "JEI bookmarks/settings, FTB Chunks/Library client configs, MouseTweaks & InvTweaks",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::InstanceJavaMemory,
            title: "Instance RAM & Java Path",
            description: "Copies RAM/Java overrides from instance.cfg while keeping target's ZGC JVM args",
            enabled: true,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::ResourcePacks,
            title: "Extra Resource Packs",
            description: "Copies user-added resourcepacks/ not already shipped in target",
            enabled: false,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::Screenshots,
            title: "Screenshots",
            description: "screenshots/ (copies screenshots into target)",
            enabled: false,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::ServersDat,
            title: "Multiplayer Server List",
            description: "servers.dat (only enable if you added extra servers beyond itmc.se)",
            enabled: false,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
        MigrationItem {
            kind: CategoryKind::SingleplayerSaves,
            title: "Singleplayer Worlds",
            description: "saves/ (copies singleplayer worlds into target)",
            enabled: false,
            available: false,
            file_count: 0,
            total_bytes: 0,
        },
    ]
}

fn collect_rel_files_stats(mc_dir: &Path, rels: &[&str]) -> (usize, u64) {
    let mut c = 0;
    let mut b = 0;
    for rel in rels {
        let p = mc_dir.join(rel);
        if p.is_file() {
            c += 1;
            b += fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
        }
    }
    (c, b)
}

fn dir_stats(path: &Path) -> (usize, u64) {
    if !path.exists() {
        return (0, 0);
    }
    if path.is_file() {
        return (1, fs::metadata(path).map(|m| m.len()).unwrap_or(0));
    }
    let mut count = 0;
    let mut bytes = 0;
    for entry in WalkDir::new(path).into_iter().flatten() {
        if entry.file_type().is_file() {
            count += 1;
            bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (count, bytes)
}

fn collect_shader_files(src_mc: &Path, dst_mc: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    let iris = src_mc.join("config/iris.properties");
    if iris.is_file() {
        pairs.push((iris, dst_mc.join("config/iris.properties")));
    }
    let src_sp = src_mc.join("shaderpacks");
    let dst_sp = dst_mc.join("shaderpacks");
    if src_sp.is_dir() {
        if let Ok(entries) = fs::read_dir(&src_sp) {
            for e in entries.flatten() {
                let p = e.path();
                let name = e.file_name();
                let dst_p = dst_sp.join(&name);
                // Always copy shader config .txt files; copy shaderpacks only if not already in target
                let is_txt = p.extension().and_then(|s| s.to_str()) == Some("txt");
                if is_txt || !dst_p.exists() {
                    if p.is_file() {
                        pairs.push((p, dst_p));
                    } else if p.is_dir() {
                        for sub in WalkDir::new(&p).into_iter().flatten() {
                            if sub.file_type().is_file() {
                                if let Ok(rel) = sub.path().strip_prefix(&src_sp) {
                                    pairs.push((sub.path().to_path_buf(), dst_sp.join(rel)));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    pairs
}

fn collect_extra_dir_files(src_dir: &Path, dst_dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    if !src_dir.is_dir() {
        return pairs;
    }
    if let Ok(entries) = fs::read_dir(src_dir) {
        for e in entries.flatten() {
            let p = e.path();
            let dst_p = dst_dir.join(e.file_name());
            if dst_p.exists() {
                continue;
            }
            if p.is_file() {
                pairs.push((p, dst_p));
            } else if p.is_dir() {
                for sub in WalkDir::new(&p).into_iter().flatten() {
                    if sub.file_type().is_file() {
                        if let Ok(rel) = sub.path().strip_prefix(src_dir) {
                            pairs.push((sub.path().to_path_buf(), dst_dir.join(rel)));
                        }
                    }
                }
            }
        }
    }
    pairs
}

fn collect_dir_recursive(src_dir: &Path, dst_dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    let mut pairs = Vec::new();
    if !src_dir.is_dir() {
        return pairs;
    }
    for sub in WalkDir::new(src_dir).into_iter().flatten() {
        if sub.file_type().is_file() {
            if let Ok(rel) = sub.path().strip_prefix(src_dir) {
                pairs.push((sub.path().to_path_buf(), dst_dir.join(rel)));
            }
        }
    }
    pairs
}

pub fn refresh_item_stats(items: &mut [MigrationItem], src: &PrismInstance, dst: &PrismInstance) {
    for item in items.iter_mut() {
        let (count, bytes) = match item.kind {
            CategoryKind::OptionsTxt => collect_rel_files_stats(&src.mc_dir, KEYBIND_AND_OPTION_FILES),
            CategoryKind::JourneyMap => dir_stats(&src.mc_dir.join("journeymap")),
            CategoryKind::DistantHorizonsConfig => {
                dir_stats(&src.mc_dir.join("config/DistantHorizons.toml"))
            }
            CategoryKind::DistantHorizonsCache => {
                dir_stats(&src.mc_dir.join("Distant_Horizons_server_data"))
            }
            CategoryKind::ShadersAndIris => {
                let pairs = collect_shader_files(&src.mc_dir, &dst.mc_dir);
                let b: u64 = pairs
                    .iter()
                    .map(|(s, _)| fs::metadata(s).map(|m| m.len()).unwrap_or(0))
                    .sum();
                (pairs.len(), b)
            }
            CategoryKind::ClientPerfConfigs => {
                collect_rel_files_stats(&src.mc_dir, CLIENT_PERF_CONFIGS)
            }
            CategoryKind::ClientUiConfigs => {
                let (mut c, mut b) = collect_rel_files_stats(&src.mc_dir, CLIENT_UI_FILES);
                let (wc, wb) = dir_stats(&src.mc_dir.join("config/jei/world"));
                c += wc;
                b += wb;
                (c, b)
            }
            CategoryKind::InstanceJavaMemory => {
                let cfg = parse_ini_flat(&src.dir.join("instance.cfg"));
                let present = INSTANCE_CFG_KEYS.iter().any(|k| cfg.contains_key(*k));
                (usize::from(present), 0)
            }
            CategoryKind::ResourcePacks => {
                let pairs = collect_extra_dir_files(
                    &src.mc_dir.join("resourcepacks"),
                    &dst.mc_dir.join("resourcepacks"),
                );
                let b: u64 = pairs
                    .iter()
                    .map(|(s, _)| fs::metadata(s).map(|m| m.len()).unwrap_or(0))
                    .sum();
                (pairs.len(), b)
            }
            CategoryKind::Screenshots => dir_stats(&src.mc_dir.join("screenshots")),
            CategoryKind::ServersDat => dir_stats(&src.mc_dir.join("servers.dat")),
            CategoryKind::SingleplayerSaves => dir_stats(&src.mc_dir.join("saves")),
        };
        item.file_count = count;
        item.total_bytes = bytes;
        item.available = count > 0;
    }
}

pub fn run_migration(
    src: PrismInstance,
    dst: PrismInstance,
    selected: Vec<CategoryKind>,
    create_backup: bool,
    tx: Sender<ProgressEvent>,
) {
    let res = run_migration_inner(&src, &dst, &selected, create_backup, &tx);
    let _ = tx.send(ProgressEvent::Done(res));
}

fn run_migration_inner(
    src: &PrismInstance,
    dst: &PrismInstance,
    selected: &[CategoryKind],
    create_backup: bool,
    tx: &Sender<ProgressEvent>,
) -> Result<MigrationSummary, String> {
    if src.dir == dst.dir {
        return Err("Source and target instances cannot be the same.".to_string());
    }

    let mut copy_pairs: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut migrate_instance_cfg = false;

    for kind in selected {
        match kind {
            CategoryKind::OptionsTxt => {
                for rel in KEYBIND_AND_OPTION_FILES {
                    let p = src.mc_dir.join(rel);
                    if p.is_file() {
                        copy_pairs.push((p, dst.mc_dir.join(rel)));
                    }
                }
            }
            CategoryKind::JourneyMap => {
                copy_pairs.extend(collect_dir_recursive(
                    &src.mc_dir.join("journeymap"),
                    &dst.mc_dir.join("journeymap"),
                ));
            }
            CategoryKind::DistantHorizonsConfig => {
                let p = src.mc_dir.join("config/DistantHorizons.toml");
                if p.is_file() {
                    copy_pairs.push((p, dst.mc_dir.join("config/DistantHorizons.toml")));
                }
            }
            CategoryKind::DistantHorizonsCache => {
                copy_pairs.extend(collect_dir_recursive(
                    &src.mc_dir.join("Distant_Horizons_server_data"),
                    &dst.mc_dir.join("Distant_Horizons_server_data"),
                ));
            }
            CategoryKind::ShadersAndIris => {
                copy_pairs.extend(collect_shader_files(&src.mc_dir, &dst.mc_dir));
            }
            CategoryKind::ClientPerfConfigs => {
                for rel in CLIENT_PERF_CONFIGS {
                    let p = src.mc_dir.join(rel);
                    if p.is_file() {
                        copy_pairs.push((p, dst.mc_dir.join(rel)));
                    }
                }
            }
            CategoryKind::ClientUiConfigs => {
                for rel in CLIENT_UI_FILES {
                    let p = src.mc_dir.join(rel);
                    if p.is_file() {
                        copy_pairs.push((p, dst.mc_dir.join(rel)));
                    }
                }
                copy_pairs.extend(collect_dir_recursive(
                    &src.mc_dir.join("config/jei/world"),
                    &dst.mc_dir.join("config/jei/world"),
                ));
            }
            CategoryKind::InstanceJavaMemory => {
                migrate_instance_cfg = true;
            }
            CategoryKind::ResourcePacks => {
                copy_pairs.extend(collect_extra_dir_files(
                    &src.mc_dir.join("resourcepacks"),
                    &dst.mc_dir.join("resourcepacks"),
                ));
            }
            CategoryKind::Screenshots => {
                copy_pairs.extend(collect_dir_recursive(
                    &src.mc_dir.join("screenshots"),
                    &dst.mc_dir.join("screenshots"),
                ));
            }
            CategoryKind::ServersDat => {
                let p = src.mc_dir.join("servers.dat");
                if p.is_file() {
                    copy_pairs.push((p, dst.mc_dir.join("servers.dat")));
                }
            }
            CategoryKind::SingleplayerSaves => {
                copy_pairs.extend(collect_dir_recursive(
                    &src.mc_dir.join("saves"),
                    &dst.mc_dir.join("saves"),
                ));
            }
        }
    }

    // Deduplicate destination paths
    let mut seen_dst = HashMap::new();
    let mut deduped = Vec::with_capacity(copy_pairs.len());
    for (s, d) in copy_pairs {
        if seen_dst.insert(d.clone(), ()).is_none() {
            deduped.push((s, d));
        }
    }

    let backup_dir = if create_backup {
        let ts = Local::now().format("%Y%m%d-%H%M%S");
        Some(dst.dir.join(format!(".itmc-migration-backup-{ts}")))
    } else {
        None
    };

    let total_steps = deduped.len() + usize::from(migrate_instance_cfg);
    if total_steps == 0 {
        return Err("Nothing to migrate for the selected categories.".to_string());
    }

    let _ = tx.send(ProgressEvent::Log(format!(
        "Migrating {} file(s) from '{}' -> '{}'...",
        deduped.len(),
        src.display_name,
        dst.display_name
    )));

    let mut files_copied = 0usize;
    let mut bytes_copied = 0u64;
    let mut backup_used = false;

    for (idx, (src_path, dst_path)) in deduped.iter().enumerate() {
        if let Some(bdir) = &backup_dir {
            if dst_path.is_file() {
                if let Ok(rel) = dst_path.strip_prefix(&dst.dir) {
                    let backup_target = bdir.join(rel);
                    if let Some(parent) = backup_target.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    fs::copy(dst_path, &backup_target)
                        .map_err(|e| format!("Backup failed for {}: {e}", dst_path.display()))?;
                    backup_used = true;
                }
            }
        }

        if let Some(parent) = dst_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed creating {}: {e}", parent.display()))?;
        }

        let copied = fs::copy(src_path, dst_path)
            .map_err(|e| format!("Copy failed ({} -> {}): {e}", src_path.display(), dst_path.display()))?;
        files_copied += 1;
        bytes_copied += copied;

        let is_options = dst_path.file_name().and_then(|s| s.to_str()) == Some("options.txt");
        if is_options {
            let keybind_count = fs::read_to_string(dst_path)
                .map(|t| t.lines().filter(|l| l.starts_with("key_")).count())
                .unwrap_or(0);
            let _ = tx.send(ProgressEvent::Log(format!(
                "  copied options.txt ({keybind_count} keybinds)"
            )));
            let _ = tx.send(ProgressEvent::Progress((idx + 1) as f32 / total_steps as f32));
        } else if idx % 25 == 0 || idx + 1 == deduped.len() {
            let rel_label = dst_path
                .strip_prefix(&dst.mc_dir)
                .unwrap_or(dst_path)
                .display();
            let _ = tx.send(ProgressEvent::Log(format!("  copied {rel_label}")));
            let _ = tx.send(ProgressEvent::Progress((idx + 1) as f32 / total_steps as f32));
        }
    }

    if migrate_instance_cfg {
        merge_instance_cfg(&src.dir.join("instance.cfg"), &dst.dir.join("instance.cfg"), backup_dir.as_deref())?;
        if backup_dir.is_some() {
            backup_used = true;
        }
        let _ = tx.send(ProgressEvent::Log(
            "  merged RAM & Java settings into target instance.cfg (preserved target JVM args)".to_string(),
        ));
        let _ = tx.send(ProgressEvent::Progress(1.0));
    }

    Ok(MigrationSummary {
        files_copied,
        bytes_copied,
        backup_dir: if backup_used { backup_dir } else { None },
    })
}

fn merge_instance_cfg(src_cfg: &Path, dst_cfg: &Path, backup_dir: Option<&Path>) -> Result<(), String> {
    if !src_cfg.is_file() || !dst_cfg.is_file() {
        return Ok(());
    }
    if let Some(bdir) = backup_dir {
        let _ = fs::create_dir_all(bdir);
        fs::copy(dst_cfg, bdir.join("instance.cfg"))
            .map_err(|e| format!("Failed backing up instance.cfg: {e}"))?;
    }

    let src_map = parse_ini_flat(src_cfg);
    let mut updates: HashMap<&str, String> = HashMap::new();
    for key in INSTANCE_CFG_KEYS {
        if let Some(val) = src_map.get(*key) {
            updates.insert(*key, val.clone());
        }
    }
    if updates.is_empty() {
        return Ok(());
    }

    let dst_text = fs::read_to_string(dst_cfg).map_err(|e| format!("Read instance.cfg: {e}"))?;
    let mut out_lines = Vec::new();
    let mut replaced = HashMap::new();

    for line in dst_text.lines() {
        if let Some((k, _)) = line.split_once('=') {
            let key = k.trim();
            if let Some(new_val) = updates.get(key) {
                out_lines.push(format!("{key}={new_val}"));
                replaced.insert(key.to_string(), ());
                continue;
            }
        }
        out_lines.push(line.to_string());
    }

    for key in INSTANCE_CFG_KEYS {
        if !replaced.contains_key(*key) {
            if let Some(val) = updates.get(*key) {
                out_lines.push(format!("{key}={val}"));
            }
        }
    }

    fs::write(dst_cfg, out_lines.join("\n") + "\n")
        .map_err(|e| format!("Write instance.cfg: {e}"))?;
    Ok(())
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
