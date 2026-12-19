#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod migrate;
mod prism;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;

use crate::migrate::{
    default_items, format_bytes, refresh_item_stats, run_migration, CategoryKind, MigrationItem,
    MigrationSummary, ProgressEvent,
};
use crate::prism::{discover_prism_roots, scan_instances, PrismInstance};

const ITMC_GREEN: egui::Color32 = egui::Color32::from_rgb(34, 197, 94);
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

struct MigratorApp {
    prism_roots: Vec<PathBuf>,
    selected_root: Option<PathBuf>,
    all_instances: Vec<PrismInstance>,
    show_all_instances: bool,
    source_idx: Option<usize>,
    target_idx: Option<usize>,
    items: Vec<MigrationItem>,
    create_backup: bool,

    running: bool,
    progress: f32,
    logs: Vec<String>,
    rx: Option<Receiver<ProgressEvent>>,
    last_result: Option<Result<MigrationSummary, String>>,
}

impl MigratorApp {
    fn new() -> Self {
        let roots = discover_prism_roots();
        let selected_root = roots.first().cloned();
        let mut app = Self {
            prism_roots: roots,
            selected_root,
            all_instances: Vec::new(),
            show_all_instances: false,
            source_idx: None,
            target_idx: None,
            items: default_items(),
            create_backup: true,
            running: false,
            progress: 0.0,
            logs: Vec::new(),
            rx: None,
            last_result: None,
        };
        app.reload_instances();
        app
    }

    fn visible_indices(&self) -> Vec<usize> {
        self.all_instances
            .iter()
            .enumerate()
            .filter(|(_, inst)| self.show_all_instances || inst.is_itmc)
            .map(|(i, _)| i)
            .collect()
    }

    fn reload_instances(&mut self) {
        self.all_instances = self
            .selected_root
            .as_deref()
            .map(scan_instances)
            .unwrap_or_default();

        // If no ITMC instances were matched, automatically show all instances so the user isn't stuck
        if !self.all_instances.iter().any(|i| i.is_itmc) && !self.all_instances.is_empty() {
            self.show_all_instances = true;
        }

        let vis = self.visible_indices();
        // Newest is target (vis[0]), previous is source (vis[1])
        self.target_idx = vis.first().copied();
        self.source_idx = vis.get(1).copied().or_else(|| vis.first().copied());
        self.refresh_stats();
    }

    fn refresh_stats(&mut self) {
        if let (Some(si), Some(ti)) = (self.source_idx, self.target_idx) {
            if let (Some(src), Some(dst)) = (self.all_instances.get(si), self.all_instances.get(ti))
            {
                refresh_item_stats(&mut self.items, src, dst);
                return;
            }
        }
        for item in &mut self.items {
            item.available = false;
            item.file_count = 0;
            item.total_bytes = 0;
        }
    }

    fn start_migration(&mut self) {
        let (Some(si), Some(ti)) = (self.source_idx, self.target_idx) else {
            return;
        };
        if si == ti {
            return;
        }
        let src = self.all_instances[si].clone();
        let dst = self.all_instances[ti].clone();
        let selected: Vec<CategoryKind> = self
            .items
            .iter()
            .filter(|i| i.enabled && i.available)
            .map(|i| i.kind)
            .collect();
        if selected.is_empty() {
            return;
        }

        let (tx, rx) = mpsc::channel();
        self.running = true;
        self.progress = 0.0;
        self.logs.clear();
        self.last_result = None;
        self.rx = Some(rx);

        let create_backup = self.create_backup;
        thread::spawn(move || run_migration(src, dst, selected, create_backup, tx));
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        let mut finished = false;
        if let Some(rx) = &self.rx {
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    ProgressEvent::Log(line) => self.logs.push(line),
                    ProgressEvent::Progress(p) => self.progress = p,
                    ProgressEvent::Done(res) => {
                        self.last_result = Some(res);
                        self.running = false;
                        self.progress = 1.0;
                        finished = true;
                    }
                }
            }
        }
        if finished {
            self.rx = None;
            self.refresh_stats();
        }
        if self.running {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for MigratorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);

        let mut visuals = ctx.style().visuals.clone();
        visuals.selection.bg_fill = ITMC_GREEN.gamma_multiply(0.35);
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, ITMC_GREEN);
        ctx.set_visuals(visuals);

        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(
                    egui::RichText::new("ITMC ATM10")
                        .color(ITMC_GREEN)
                        .strong(),
                );
                ui.heading("Settings Migrator");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("PrismLauncher Helper")
                            .weak()
                            .small(),
                    );
                });
            });
            ui.add_space(4.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            // 1. PrismLauncher directory picker
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("PrismLauncher folder:").strong());
                    let root_text = self
                        .selected_root
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "Not found — click Browse...".to_string());

                    egui::ComboBox::from_id_salt("prism_root_combo")
                        .selected_text(&root_text)
                        .width(ui.available_width() - 165.0)
                        .show_ui(ui, |ui| {
                            let roots = self.prism_roots.clone();
                            for r in roots {
                                let label = r.display().to_string();
                                if ui
                                    .selectable_label(self.selected_root.as_ref() == Some(&r), label)
                                    .clicked()
                                {
                                    self.selected_root = Some(r);
                                    self.reload_instances();
                                }
                            }
                        });

                    if ui.add_enabled(!self.running, egui::Button::new("Browse...")).clicked() {
                        if let Some(picked) = rfd::FileDialog::new()
                            .set_title("Select PrismLauncher Data Folder")
                            .pick_folder()
                        {
                            if !self.prism_roots.contains(&picked) {
                                self.prism_roots.push(picked.clone());
                            }
                            self.selected_root = Some(picked);
                            self.reload_instances();
                        }
                    }

                    if ui.add_enabled(!self.running, egui::Button::new("Refresh")).clicked() {
                        self.reload_instances();
                    }
                });
            });

            ui.add_space(8.0);

            // 2. Source & Target instance selectors
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Instances").strong());
                    if ui
                        .add_enabled(
                            !self.running && self.source_idx.is_some() && self.target_idx.is_some(),
                            egui::Button::new("Swap"),
                        )
                        .clicked()
                    {
                        std::mem::swap(&mut self.source_idx, &mut self.target_idx);
                        self.refresh_stats();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .checkbox(&mut self.show_all_instances, "Show non-ITMC instances")
                            .changed()
                        {
                            self.refresh_stats();
                        }
                    });
                });
                ui.label(
                    egui::RichText::new("Tip: close Minecraft before migrating so it doesn't overwrite options.txt on exit.")
                        .small()
                        .weak(),
                );
                ui.add_space(4.0);

                let vis = self.visible_indices();
                if vis.is_empty() {
                    ui.colored_label(
                        egui::Color32::YELLOW,
                        "No PrismLauncher instances found in this folder.",
                    );
                } else {
                    let mut changed = false;
                    egui::Grid::new("inst_grid")
                        .num_columns(2)
                        .spacing([12.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("From (old instance):");
                            let src_label = self
                                .source_idx
                                .and_then(|i| self.all_instances.get(i))
                                .map(PrismInstance::label)
                                .unwrap_or_else(|| "Select source...".to_string());
                            egui::ComboBox::from_id_salt("src_combo")
                                .selected_text(src_label)
                                .width(420.0)
                                .show_ui(ui, |ui| {
                                    for &i in &vis {
                                        let lbl = self.all_instances[i].label();
                                        if ui.selectable_label(self.source_idx == Some(i), lbl).clicked() {
                                            self.source_idx = Some(i);
                                            changed = true;
                                        }
                                    }
                                });
                            ui.end_row();

                            ui.label("To (new instance):");
                            let dst_label = self
                                .target_idx
                                .and_then(|i| self.all_instances.get(i))
                                .map(PrismInstance::label)
                                .unwrap_or_else(|| "Select target...".to_string());
                            egui::ComboBox::from_id_salt("dst_combo")
                                .selected_text(dst_label)
                                .width(420.0)
                                .show_ui(ui, |ui| {
                                    for &i in &vis {
                                        let lbl = self.all_instances[i].label();
                                        if ui.selectable_label(self.target_idx == Some(i), lbl).clicked() {
                                            self.target_idx = Some(i);
                                            changed = true;
                                        }
                                    }
                                });
                            ui.end_row();
                        });
                    if changed {
                        self.refresh_stats();
                    }

                    if self.source_idx.is_some() && self.source_idx == self.target_idx {
                        ui.add_space(4.0);
                        ui.colored_label(
                            egui::Color32::from_rgb(250, 204, 21),
                            "Select two different instances to migrate between them.",
                        );
                    }
                }
            });

            ui.add_space(8.0);

            // 3. Smart category checklist
            ui.label(egui::RichText::new("What to migrate").strong());
            ui.add_space(2.0);
            egui::ScrollArea::vertical()
                .id_salt("categories_scroll")
                .max_height(265.0)
                .show(ui, |ui| {
                    for item in &mut self.items {
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                !self.running && item.available,
                                egui::Checkbox::new(&mut item.enabled, egui::RichText::new(item.title).strong()),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if item.available {
                                    let badge = if item.total_bytes > 0 {
                                        format!("{} files · {}", item.file_count, format_bytes(item.total_bytes))
                                    } else {
                                        "present".to_string()
                                    };
                                    ui.label(egui::RichText::new(badge).small().color(ITMC_GREEN));
                                } else {
                                    ui.label(egui::RichText::new("not found in source").small().weak());
                                }
                            });
                        });
                        ui.indent(item.title, |ui| {
                            ui.label(egui::RichText::new(item.description).small().weak());
                        });
                        ui.add_space(3.0);
                    }
                });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            // 4. Backup option + Action button
            let selected_bytes: u64 = self
                .items
                .iter()
                .filter(|i| i.enabled && i.available)
                .map(|i| i.total_bytes)
                .sum();
            let selected_count: usize = self
                .items
                .iter()
                .filter(|i| i.enabled && i.available)
                .count();
            let can_run = !self.running
                && self.source_idx.is_some()
                && self.target_idx.is_some()
                && self.source_idx != self.target_idx
                && selected_count > 0;

            ui.horizontal(|ui| {
                ui.add_enabled(
                    !self.running,
                    egui::Checkbox::new(&mut self.create_backup, "Backup overwritten files in target"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn_label = if self.running {
                        "Migrating...".to_string()
                    } else if selected_count > 0 {
                        format!("Migrate ({} categories · {})", selected_count, format_bytes(selected_bytes))
                    } else {
                        "Migrate".to_string()
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(btn_label).strong().color(egui::Color32::BLACK),
                    )
                    .fill(if can_run { ITMC_GREEN } else { egui::Color32::GRAY });
                    if ui.add_enabled(can_run, btn).clicked() {
                        self.start_migration();
                    }
                });
            });

            if self.running || self.progress > 0.0 {
                ui.add_space(6.0);
                ui.add(egui::ProgressBar::new(self.progress).show_percentage());
            }

            if let Some(res) = &self.last_result {
                ui.add_space(6.0);
                match res {
                    Ok(summary) => {
                        let backup_note = summary
                            .backup_dir
                            .as_ref()
                            .map(|p| format!(" (backup: {})", p.file_name().unwrap_or_default().to_string_lossy()))
                            .unwrap_or_default();
                        ui.colored_label(
                            ITMC_GREEN,
                            format!(
                                "Done! Migrated {} file(s) ({}){backup_note}.",
                                summary.files_copied,
                                format_bytes(summary.bytes_copied)
                            ),
                        );
                    }
                    Err(err) => {
                        ui.colored_label(egui::Color32::LIGHT_RED, format!("Error: {err}"));
                    }
                }
            }

            if !self.logs.is_empty() {
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("log_scroll")
                    .max_height(80.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        for line in &self.logs {
                            ui.label(egui::RichText::new(line).monospace().small().weak());
                        }
                    });
            }
        });
    }
}

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([660.0, 620.0])
        .with_min_inner_size([560.0, 520.0]);
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "ITMC ATM10 Settings Migrator",
        options,
        Box::new(|_cc| Ok(Box::new(MigratorApp::new()))),
    )
}
