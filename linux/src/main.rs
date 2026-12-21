mod core;
mod crash_report;

use core::{Catalog, CatalogApp, PkgManager};
use eframe::egui::{
    self, Align, Color32, CornerRadius, Layout, RichText, ScrollArea, Stroke, Vec2,
};
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

enum WorkerEvent {
    CatalogLoaded(Catalog, String),
    ActionFinished { ok: bool, message: String, installed: HashSet<String> },
}

struct AppManagerGui {
    apps: Vec<CatalogApp>,
    installed: HashSet<String>,
    pm: PkgManager,
    selected_category: String,
    search: String,
    dark_mode: bool,
    status: String,
    busy: bool,
    rx: Receiver<WorkerEvent>,
    tx: mpsc::Sender<WorkerEvent>,
    smoke_exit_at: Option<Instant>,
}

impl AppManagerGui {
    fn new(cc: &eframe::CreationContext<'_>, smoke_exit_ms: Option<u64>) -> Self {
        let (tx, rx) = mpsc::channel();
        let pm = PkgManager::detect();
        let fallback: Catalog =
            serde_json::from_str(core::EMBEDDED_CATALOG).expect("valid embedded catalog");
        let installed = core::detect_installed_ids(&fallback.apps);

        // Fetch live catalog in background
        let tx_clone = tx.clone();
        thread::spawn(move || {
            let (cat, msg) = core::fetch_catalog();
            let _ = tx_clone.send(WorkerEvent::CatalogLoaded(cat, msg));
        });

        cc.egui_ctx.set_visuals(egui::Visuals::light());

        Self {
            apps: fallback.apps,
            installed,
            pm,
            selected_category: "All".to_string(),
            search: String::new(),
            dark_mode: false,
            status: format!("Package manager: {} · Syncing catalog…", pm.label()),
            busy: false,
            rx,
            tx,
            smoke_exit_at: smoke_exit_ms.map(|ms| Instant::now() + Duration::from_millis(ms)),
        }
    }

    fn spawn_refresh(&mut self) {
        let tx = self.tx.clone();
        self.status = "Refreshing catalog…".to_string();
        thread::spawn(move || {
            let (cat, msg) = core::fetch_catalog();
            let _ = tx.send(WorkerEvent::CatalogLoaded(cat, msg));
        });
    }

    fn spawn_install(&mut self, app: CatalogApp) {
        let tx = self.tx.clone();
        let pm = self.pm;
        let all_apps = self.apps.clone();
        self.busy = true;
        self.status = format!("Installing {}…", app.name);
        thread::spawn(move || {
            let res = core::install_app(&app, pm);
            let installed = core::detect_installed_ids(&all_apps);
            let (ok, message) = match res {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            };
            let _ = tx.send(WorkerEvent::ActionFinished {
                ok,
                message,
                installed,
            });
        });
    }

    fn spawn_uninstall(&mut self, app: CatalogApp) {
        let tx = self.tx.clone();
        let pm = self.pm;
        let all_apps = self.apps.clone();
        self.busy = true;
        self.status = format!("Uninstalling {}…", app.name);
        thread::spawn(move || {
            let res = core::uninstall_app(&app, pm);
            let installed = core::detect_installed_ids(&all_apps);
            let (ok, message) = match res {
                Ok(m) => (true, m),
                Err(e) => (false, e),
            };
            let _ = tx.send(WorkerEvent::ActionFinished {
                ok,
                message,
                installed,
            });
        });
    }
}

impl eframe::App for AppManagerGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(exit_at) = self.smoke_exit_at {
            if Instant::now() >= exit_at {
                println!("SMOKE_OK apps={} pm={}", self.apps.len(), self.pm.label());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }

        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                WorkerEvent::CatalogLoaded(cat, msg) => {
                    self.installed = core::detect_installed_ids(&cat.apps);
                    self.apps = cat.apps;
                    self.status = format!("{msg} · {} apps", self.apps.len());
                }
                WorkerEvent::ActionFinished {
                    ok,
                    message,
                    installed,
                } => {
                    self.busy = false;
                    self.installed = installed;
                    self.status = if ok {
                        message
                    } else {
                        format!("Error: {message}")
                    };
                }
            }
        }

        let accent_bar = Color32::from_rgb(0x5B, 0x5F, 0xC7);
        egui::TopBottomPanel::top("header")
            .exact_height(48.0)
            .frame(egui::Frame::NONE.fill(accent_bar).inner_margin(egui::Margin::symmetric(14, 8)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        RichText::new("Rust App Manager")
                            .color(Color32::WHITE)
                            .size(16.0)
                            .strong(),
                    );
                    ui.label(
                        RichText::new("Linux")
                            .color(Color32::from_rgb(224, 231, 255))
                            .size(12.0),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Refresh").clicked() {
                            self.spawn_refresh();
                        }
                        if ui
                            .button(if self.dark_mode { "Light" } else { "Dark" })
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            ctx.set_visuals(if self.dark_mode {
                                egui::Visuals::dark()
                            } else {
                                egui::Visuals::light()
                            });
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search)
                                .hint_text("Search catalog…")
                                .desired_width(210.0),
                        );
                    });
                });
            });

        egui::TopBottomPanel::bottom("status")
            .exact_height(26.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(&self.status).size(11.5));
                    if self.busy {
                        ui.spinner();
                    }
                });
            });

        egui::SidePanel::left("categories")
            .exact_width(175.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new("CATEGORIES").size(11.0).strong());
                ui.add_space(4.0);
                for cat in [
                    "All",
                    "Featured",
                    "Installed",
                    "Productivity",
                    "Utilities",
                    "Developer",
                    "Media",
                    "Communication",
                ] {
                    let selected = self.selected_category == cat;
                    if ui
                        .selectable_label(selected, cat)
                        .clicked()
                    {
                        self.selected_category = cat.to_string();
                    }
                }
            });

        let q = self.search.trim().to_lowercase();
        let filtered: Vec<CatalogApp> = self
            .apps
            .iter()
            .filter(|a| {
                let cat_ok = match self.selected_category.as_str() {
                    "All" => true,
                    "Featured" => a.featured,
                    "Installed" => self.installed.contains(&a.id),
                    other => a.category.eq_ignore_ascii_case(other),
                };
                let q_ok = q.is_empty()
                    || a.name.to_lowercase().contains(&q)
                    || a.tagline.to_lowercase().contains(&q)
                    || a.description.to_lowercase().contains(&q);
                cat_ok && q_ok
            })
            .cloned()
            .collect();

        let mut action_install: Option<CatalogApp> = None;
        let mut action_uninstall: Option<CatalogApp> = None;
        let mut action_launch: Option<CatalogApp> = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(6.0);
                for app in filtered {
                    let is_installed = self.installed.contains(&app.id);
                    let accent = parse_hex(&app.accent);
                    egui::Frame::NONE
                        .fill(if self.dark_mode {
                            Color32::from_rgb(38, 40, 48)
                        } else {
                            Color32::from_rgb(248, 249, 252)
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if self.dark_mode {
                                Color32::from_rgb(60, 64, 76)
                            } else {
                                Color32::from_rgb(226, 229, 236)
                            },
                        ))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), egui::Sense::hover());
                                ui.painter().rect_filled(rect, CornerRadius::same(10), accent);
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    if app.badge.is_empty() { "?" } else { &app.badge },
                                    egui::FontId::proportional(17.0),
                                    Color32::WHITE,
                                );
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&app.name).size(15.0).strong());
                                        ui.label(
                                            RichText::new(format!("[{}]", app.grade()))
                                                .size(11.0)
                                                .color(accent),
                                        );
                                        if is_installed {
                                            ui.label(
                                                RichText::new("● Installed")
                                                    .size(11.0)
                                                    .color(Color32::from_rgb(22, 163, 74)),
                                            );
                                        }
                                    });
                                    ui.label(RichText::new(&app.tagline).size(12.5).strong());
                                    ui.label(RichText::new(&app.description).size(11.5).weak());
                                });
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if !app.homepage.is_empty() && ui.small_button("Web").clicked() {
                                        core::open_url(&app.homepage);
                                    }
                                    if is_installed {
                                        if ui.add_enabled(!self.busy, egui::Button::new("Uninstall")).clicked() {
                                            action_uninstall = Some(app.clone());
                                        }
                                        if ui.button("Launch").clicked() {
                                            action_launch = Some(app.clone());
                                        }
                                    } else {
                                        let can_install = app.supports_github_linux()
                                            || app.system_pkg_candidate().is_some();
                                        let btn = egui::Button::new(
                                            RichText::new(if can_install { "Install" } else { "Web Only" })
                                                .color(Color32::WHITE),
                                        )
                                        .fill(if can_install {
                                            accent
                                        } else {
                                            Color32::from_gray(140)
                                        });
                                        if ui.add_enabled(!self.busy && can_install, btn).clicked() {
                                            action_install = Some(app.clone());
                                        }
                                    }
                                });
                            });
                        });
                    ui.add_space(6.0);
                }
            });
        });

        if let Some(app) = action_install {
            self.spawn_install(app);
        }
        if let Some(app) = action_uninstall {
            self.spawn_uninstall(app);
        }
        if let Some(app) = action_launch {
            match core::launch_app(&app) {
                Ok(m) => self.status = m,
                Err(e) => self.status = format!("Error: {e}"),
            }
        }
    }
}

fn parse_hex(hex: &str) -> Color32 {
    let clean = hex.trim().trim_start_matches('#');
    if clean.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        ) {
            return Color32::from_rgb(r, g, b);
        }
    }
    Color32::from_rgb(0x5B, 0x5F, 0xC7)
}

fn parse_smoke_exit_ms() -> Option<u64> {
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--smoke-exit-ms" && i + 1 < args.len() {
            return args[i + 1].parse::<u64>().ok();
        }
        i += 1;
    }
    None
}

fn main() -> eframe::Result<()> {
    crash_report::install_panic_hook();
    let smoke_exit_ms = parse_smoke_exit_ms();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rust App Manager")
            .with_inner_size([1020.0, 680.0])
            .with_min_inner_size([760.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Rust App Manager",
        options,
        Box::new(move |cc| Ok(Box::new(AppManagerGui::new(cc, smoke_exit_ms)))),
    )
}

#[cfg(test)]
mod tests {
    use super::core;

    #[test]
    fn embedded_catalog_parses() {
        let cat: core::Catalog = serde_json::from_str(core::EMBEDDED_CATALOG).unwrap();
        assert!(!cat.apps.is_empty());
        assert!(cat.apps.iter().any(|a| a.id == "rust-explorer"));
    }
}
