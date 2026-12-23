use crate::tray::{SystemTray, TrayAction};
use eframe::egui;
use std::time::Duration;
use virtmon_core::{
    builtin_presets, find_preset, AspectRatio, BackendDiagnostic, BackendKind, MonitorId,
    MonitorManager, Position, VirtualMonitorConfig, VirtualMonitorInfo,
};
use virtmon_platform::{create_backend, detect_default_backend, diagnose_all, driver_guide};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Monitors,
    Presets,
    Diagnostics,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GuideOs {
    Windows,
    MacOs,
    Linux,
}

impl GuideOs {
    fn as_str(&self) -> &'static str {
        match self {
            GuideOs::Windows => "windows",
            GuideOs::MacOs => "macos",
            GuideOs::Linux => "linux",
        }
    }

    fn current() -> Self {
        match std::env::consts::OS {
            "macos" => GuideOs::MacOs,
            "linux" => GuideOs::Linux,
            _ => GuideOs::Windows,
        }
    }
}

pub struct VirtMonApp {
    manager: MonitorManager,
    selected_backend: BackendKind,
    monitors: Vec<VirtualMonitorInfo>,
    diagnostics: Vec<BackendDiagnostic>,
    tray: Option<SystemTray>,
    tray_error: Option<String>,

    active_tab: Tab,
    status_banner: Option<(bool, String)>,

    // Create / edit form state
    form_name: String,
    form_width: u32,
    form_height: u32,
    form_refresh: f64,
    form_hidpi: bool,
    form_scale: f64,
    form_x: i32,
    form_y: i32,
    form_diagonal: f64,
    editing_id: Option<MonitorId>,

    // Presets tab state
    aspect_filter: Option<AspectRatio>,
    show_preset_modes: bool,

    // Diagnostics tab state
    guide_os: GuideOs,
}

impl VirtMonApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());

        let selected_backend = detect_default_backend();
        let backend = create_backend(selected_backend)
            .unwrap_or_else(|_| Box::new(virtmon_core::MockBackend::in_memory()));
        let manager = MonitorManager::new(backend);
        let monitors = manager.list().unwrap_or_default();
        let diagnostics = diagnose_all();

        let (tray, tray_error) = match SystemTray::new(&monitors) {
            Ok(t) => (Some(t), None),
            Err(err) => (None, Some(err)),
        };

        let mut status_banner = None;
        #[cfg(target_os = "windows")]
        if selected_backend == BackendKind::Mock
            && (!virtmon_platform::windows_installer::is_driver_in_store()
                || !virtmon_platform::windows_installer::is_virtmon_adapter_present())
            && virtmon_platform::windows_installer::has_embedded_driver()
        {
            match virtmon_platform::windows_installer::launch_elevated_install(
                "--install-driver-elevated",
            ) {
                Ok(msg) => status_banner = Some((false, msg)),
                Err(err) => status_banner = Some((true, format!("Auto-install skipped: {err}"))),
            }
        }

        Self {
            manager,
            selected_backend,
            monitors,
            diagnostics,
            tray,
            tray_error,
            active_tab: Tab::Monitors,
            status_banner,
            form_name: "VirtMon Display".to_string(),
            form_width: 2560,
            form_height: 1440,
            form_refresh: 60.0,
            form_hidpi: true,
            form_scale: 2.0,
            form_x: 0,
            form_y: 0,
            form_diagonal: 27.0,
            editing_id: None,
            aspect_filter: None,
            show_preset_modes: false,
            guide_os: GuideOs::current(),
        }
    }

    fn reload_monitors(&mut self) {
        match self.manager.list() {
            Ok(list) => {
                self.monitors = list;
                if let Some(ref mut tray) = self.tray {
                    tray.refresh(&self.monitors);
                }
            }
            Err(err) => {
                self.status_banner = Some((true, format!("Failed to list monitors: {err}")));
            }
        }
    }

    fn switch_backend(&mut self, kind: BackendKind) {
        match create_backend(kind) {
            Ok(backend) => {
                self.selected_backend = backend.kind();
                self.manager.swap_backend(backend);
                self.editing_id = None;
                self.reload_monitors();
                self.status_banner = Some((
                    false,
                    format!("Switched backend to {}", self.selected_backend.display_name()),
                ));
            }
            Err(err) => {
                self.status_banner = Some((true, format!("Cannot switch backend: {err}")));
            }
        }
    }

    fn submit_form(&mut self) {
        let cfg = VirtualMonitorConfig {
            name: self.form_name.trim().to_string(),
            width: self.form_width,
            height: self.form_height,
            refresh_rate_hz: self.form_refresh,
            scale: self.form_scale,
            hidpi: self.form_hidpi,
            position: Position {
                x: self.form_x,
                y: self.form_y,
            },
            diagonal_inches: self.form_diagonal,
            preset_id: None,
            modes: Vec::new(),
            ..VirtualMonitorConfig::default()
        };

        let result = if let Some(id) = self.editing_id.clone() {
            self.manager.update(&id, cfg)
        } else {
            self.manager.create(cfg)
        };

        match result {
            Ok(info) => {
                let verb = if self.editing_id.is_some() {
                    "Updated"
                } else {
                    "Created"
                };
                self.editing_id = None;
                self.status_banner = Some((
                    false,
                    format!(
                        "{verb} '{}' ({}x{} @ {:.0}Hz)",
                        info.config.name,
                        info.config.width,
                        info.config.height,
                        info.config.refresh_rate_hz
                    ),
                ));
                self.reload_monitors();
            }
            Err(err) => {
                self.status_banner = Some((true, err.to_string()));
            }
        }
    }

    fn create_from_preset(&mut self, preset_id: &str) {
        if find_preset(preset_id).is_none() {
            self.status_banner = Some((true, format!("Unknown preset: {preset_id}")));
            return;
        }
        match self.manager.create_from_preset(preset_id, None, None, None) {
            Ok(info) => {
                self.status_banner = Some((
                    false,
                    format!(
                        "Created '{}' ({} modes exposed)",
                        info.config.name,
                        info.config.modes.len()
                    ),
                ));
                self.reload_monitors();
            }
            Err(err) => {
                self.status_banner = Some((true, format!("Create failed: {err}")));
            }
        }
    }

    fn remove_monitor(&mut self, id: &MonitorId) {
        match self.manager.remove(id) {
            Ok(()) => {
                if self.editing_id.as_ref() == Some(id) {
                    self.editing_id = None;
                }
                self.status_banner = Some((false, format!("Removed monitor {}", id.short())));
                self.reload_monitors();
            }
            Err(err) => {
                self.status_banner = Some((true, format!("Remove failed: {err}")));
            }
        }
    }

    fn remove_all_monitors(&mut self) {
        match self.manager.remove_all() {
            Ok(count) => {
                self.editing_id = None;
                self.status_banner = Some((false, format!("Removed {count} monitor(s).")));
                self.reload_monitors();
            }
            Err(err) => {
                self.status_banner = Some((true, format!("Clear failed: {err}")));
            }
        }
    }

    fn handle_tray_actions(&mut self, ctx: &egui::Context) {
        for action in SystemTray::poll_actions() {
            match action {
                TrayAction::ShowWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::HideWindow => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
                TrayAction::QuickCreatePreset(preset_id) => {
                    self.create_from_preset(&preset_id);
                }
                TrayAction::RemoveMonitor(raw_id) => {
                    if let Ok(resolved) = self.manager.resolve_id(&raw_id) {
                        self.remove_monitor(&resolved);
                    }
                }
                TrayAction::RemoveAll => {
                    self.remove_all_monitors();
                }
                TrayAction::Quit => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn draw_top_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading(
                egui::RichText::new("VirtMon")
                    .color(egui::Color32::from_rgb(96, 165, 250))
                    .strong(),
            );
            ui.label(
                egui::RichText::new("Cross-Platform Virtual Monitor Manager")
                    .weak()
                    .small(),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Hide to Tray").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }

                let mut pending_switch = None;
                let mut current = self.selected_backend;
                egui::ComboBox::from_id_salt("backend_selector")
                    .selected_text(self.selected_backend.display_name())
                    .show_ui(ui, |ui| {
                        for &kind in BackendKind::all_concrete() {
                            if ui
                                .selectable_value(&mut current, kind, kind.display_name())
                                .clicked()
                                && kind != self.selected_backend
                            {
                                pending_switch = Some(kind);
                            }
                        }
                    });
                if let Some(kind) = pending_switch {
                    self.switch_backend(kind);
                }
                ui.label("Backend:");
            });
        });

        ui.separator();

        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.active_tab, Tab::Monitors, "Monitors");
            ui.selectable_value(
                &mut self.active_tab,
                Tab::Presets,
                "Presets (BetterDummy)",
            );
            ui.selectable_value(
                &mut self.active_tab,
                Tab::Diagnostics,
                "Diagnostics & Drivers",
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.tray.is_some() {
                    ui.colored_label(egui::Color32::from_rgb(74, 222, 128), "● Tray active");
                } else {
                    ui.colored_label(egui::Color32::from_rgb(251, 191, 36), "● Tray unavailable");
                }
            });
        });

        if self.selected_backend == BackendKind::Mock {
            ui.add_space(4.0);
            egui::Frame::none()
                .fill(egui::Color32::from_rgb(67, 40, 12))
                .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(245, 158, 11)))
                .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                .rounding(4.0)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            egui::Color32::from_rgb(253, 224, 71),
                            "⚠ SIMULATION MODE (Mock): Monitors added here do NOT appear in Windows Display Settings, macOS System Settings, or Remote Desktop.",
                        );
                        #[cfg(target_os = "windows")]
                        if virtmon_platform::windows_installer::has_embedded_driver()
                            && ui.small_button("Install VirtMonIddCx Driver (Admin)").clicked()
                        {
                            match virtmon_platform::windows_installer::launch_elevated_install(
                                "--install-driver-elevated",
                            ) {
                                Ok(msg) => self.status_banner = Some((false, msg)),
                                Err(err) => {
                                    self.status_banner = Some((true, err.to_string()));
                                }
                            }
                        }
                    });
                });
        }

        if let Some((is_err, ref msg)) = self.status_banner.clone() {
            ui.add_space(4.0);
            let color = if is_err {
                egui::Color32::from_rgb(248, 113, 113)
            } else {
                egui::Color32::from_rgb(74, 222, 128)
            };
            ui.horizontal(|ui| {
                ui.colored_label(color, msg);
                if ui.small_button("Dismiss").clicked() {
                    self.status_banner = None;
                }
            });
        }
        if let Some(ref err) = self.tray_error {
            ui.colored_label(
                egui::Color32::from_rgb(251, 191, 36),
                format!("Tray init notice: {err}"),
            );
        }
    }

    fn draw_monitors_tab(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            // Left column: active monitors list
            let left = &mut cols[0];
            left.horizontal(|ui| {
                ui.heading(format!("Active Monitors ({})", self.monitors.len()));
                if !self.monitors.is_empty() && ui.button("Remove All").clicked() {
                    self.remove_all_monitors();
                }
            });
            left.add_space(6.0);

            let mut to_remove: Option<MonitorId> = None;
            let mut to_edit: Option<VirtualMonitorInfo> = None;

            egui::ScrollArea::vertical()
                .id_salt("monitors_scroll")
                .show(left, |ui| {
                    if self.monitors.is_empty() {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.label("No virtual monitors active on this backend yet.");
                            ui.small(
                                "Use the form on the right or pick a BetterDummy preset from the Presets tab.",
                            );
                        });
                    }

                    for m in &self.monitors {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(&m.config.name);
                                if m.config.hidpi {
                                    ui.colored_label(
                                        egui::Color32::from_rgb(96, 165, 250),
                                        "[HiDPI]",
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Remove").clicked() {
                                            to_remove = Some(m.id.clone());
                                        }
                                        if ui.small_button("Edit").clicked() {
                                            to_edit = Some(m.clone());
                                        }
                                    },
                                );
                            });

                            ui.label(format!(
                                "{}×{} @ {:.0}Hz  •  {}  •  Scale {:.2}x  •  Pos ({}, {})",
                                m.config.width,
                                m.config.height,
                                m.config.refresh_rate_hz,
                                m.config.aspect_ratio_label(),
                                m.config.scale,
                                m.config.position.x,
                                m.config.position.y,
                            ));
                            ui.small(format!(
                                "ID: {}  •  Serial: #{}  •  Status: {}  •  Modes: {}  •  OS ID: {}",
                                m.id.short(),
                                m.config.serial_number,
                                m.status,
                                m.config.modes.len().max(1),
                                m.os_display_id.as_deref().unwrap_or("-")
                            ));
                            if let Some(ref note) = m.note {
                                ui.small(
                                    egui::RichText::new(note)
                                        .color(egui::Color32::from_rgb(148, 163, 184)),
                                );
                            }
                        });
                        ui.add_space(4.0);
                    }
                });

            if let Some(id) = to_remove {
                self.remove_monitor(&id);
            }
            if let Some(info) = to_edit {
                self.editing_id = Some(info.id);
                self.form_name = info.config.name;
                self.form_width = info.config.width;
                self.form_height = info.config.height;
                self.form_refresh = info.config.refresh_rate_hz;
                self.form_hidpi = info.config.hidpi;
                self.form_scale = info.config.scale;
                self.form_x = info.config.position.x;
                self.form_y = info.config.position.y;
                self.form_diagonal = info.config.diagonal_inches;
            }

            // Right column: create / edit panel
            let right = &mut cols[1];
            let heading = if self.editing_id.is_some() {
                "Edit Virtual Monitor"
            } else {
                "Create Custom Virtual Monitor"
            };
            right.heading(heading);
            right.add_space(6.0);

            egui::Frame::group(right.style()).show(right, |ui| {
                egui::Grid::new("monitor_form_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("Name:");
                        ui.text_edit_singleline(&mut self.form_name);
                        ui.end_row();

                        ui.label("Resolution:");
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut self.form_width)
                                    .range(320..=15360)
                                    .suffix(" px"),
                            );
                            ui.label("×");
                            ui.add(
                                egui::DragValue::new(&mut self.form_height)
                                    .range(200..=8640)
                                    .suffix(" px"),
                            );
                        });
                        ui.end_row();

                        ui.label("Refresh Rate:");
                        ui.add(
                            egui::Slider::new(&mut self.form_refresh, 24.0..=240.0)
                                .suffix(" Hz")
                                .step_by(1.0),
                        );
                        ui.end_row();

                        ui.label("HiDPI / Retina:");
                        ui.checkbox(&mut self.form_hidpi, "Enable HiDPI mode flag");
                        ui.end_row();

                        ui.label("Scale Factor:");
                        ui.add(
                            egui::Slider::new(&mut self.form_scale, 0.5..=3.0)
                                .suffix("x")
                                .step_by(0.25),
                        );
                        ui.end_row();

                        ui.label("Position (X, Y):");
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut self.form_x).prefix("X: "));
                            ui.add(egui::DragValue::new(&mut self.form_y).prefix("Y: "));
                        });
                        ui.end_row();

                        ui.label("Diagonal Size:");
                        ui.add(
                            egui::Slider::new(&mut self.form_diagonal, 6.0..=65.0)
                                .suffix(" in")
                                .step_by(0.5),
                        );
                        ui.end_row();
                    });

                ui.add_space(6.0);
                let mm = virtmon_core::PhysicalSizeMm::from_diagonal_inches(
                    self.form_width,
                    self.form_height,
                    self.form_diagonal,
                );
                ui.small(format!(
                    "Estimated physical panel size: {:.0} mm × {:.0} mm",
                    mm.width_mm, mm.height_mm
                ));

                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let btn_label = if self.editing_id.is_some() {
                        "Save Changes"
                    } else {
                        "Create Monitor"
                    };
                    if ui.button(egui::RichText::new(btn_label).strong()).clicked() {
                        self.submit_form();
                    }
                    if self.editing_id.is_some() && ui.button("Cancel Edit").clicked() {
                        self.editing_id = None;
                    }
                });
            });

            right.add_space(10.0);
            let caps = self.manager.capabilities();
            egui::Frame::group(right.style()).show(right, |ui| {
                ui.strong(format!("Backend: {}", self.selected_backend.display_name()));
                ui.small(&caps.notes);
                ui.add_space(4.0);
                ui.small(format!(
                    "Custom modes: {}  •  HiDPI: {}  •  Driver required: {}  •  Admin: {}",
                    yes_no(caps.supports_custom_modes),
                    yes_no(caps.supports_hidpi),
                    yes_no(caps.requires_driver_install),
                    yes_no(caps.requires_elevated_privileges),
                ));
            });
        });
    }

    fn draw_presets_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Aspect Ratio:");
            if ui
                .selectable_label(self.aspect_filter.is_none(), "All")
                .clicked()
            {
                self.aspect_filter = None;
            }
            for &ar in AspectRatio::all() {
                if ui
                    .selectable_label(self.aspect_filter == Some(ar), ar.short_label())
                    .clicked()
                {
                    self.aspect_filter = Some(ar);
                }
            }
            ui.separator();
            ui.checkbox(&mut self.show_preset_modes, "Show full mode list");
        });
        ui.add_space(8.0);

        let mut create_id: Option<&'static str> = None;

        egui::ScrollArea::vertical()
            .id_salt("presets_scroll")
            .show(ui, |ui| {
                for p in builtin_presets() {
                    if let Some(filter) = self.aspect_filter {
                        if p.aspect_ratio != filter {
                            continue;
                        }
                    }

                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.strong(p.label);
                            ui.colored_label(
                                egui::Color32::from_rgb(148, 163, 184),
                                format!("[{}]", p.aspect_ratio.short_label()),
                            );
                            if p.hidpi_recommended {
                                ui.colored_label(
                                    egui::Color32::from_rgb(96, 165, 250),
                                    "HiDPI Ready",
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Create").clicked() {
                                        create_id = Some(p.id);
                                    }
                                },
                            );
                        });
                        ui.small(format!(
                            "ID: {}  •  Default: {}×{}  •  Max Backing: {}×{}  •  {}",
                            p.id,
                            p.default_width,
                            p.default_height,
                            p.max_width,
                            p.max_height,
                            p.description
                        ));
                        if self.show_preset_modes {
                            let modes = p.generate_modes(p.default_refresh_hz, p.hidpi_recommended);
                            let list: Vec<String> = modes
                                .iter()
                                .map(|m| format!("{}×{}", m.width, m.height))
                                .collect();
                            ui.small(
                                egui::RichText::new(format!("Modes: {}", list.join("  •  ")))
                                    .color(egui::Color32::from_rgb(125, 211, 252)),
                            );
                        }
                    });
                    ui.add_space(4.0);
                }
            });

        if let Some(id) = create_id {
            self.create_from_preset(id);
            self.active_tab = Tab::Monitors;
        }
    }

    fn draw_diagnostics_tab(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Backend Diagnostics");
            if ui.button("Re-run Checks").clicked() {
                self.diagnostics = diagnose_all();
            }
        });
        ui.add_space(6.0);

        ui.columns(2, |cols| {
            egui::ScrollArea::vertical()
                .id_salt("diag_scroll")
                .show(&mut cols[0], |ui| {
                    for d in &self.diagnostics {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (badge, color) = if d.available {
                                    ("[OK]", egui::Color32::from_rgb(74, 222, 128))
                                } else {
                                    ("[--]", egui::Color32::from_rgb(248, 113, 113))
                                };
                                ui.colored_label(color, badge);
                                ui.strong(d.backend.display_name());
                            });
                            ui.small(&d.summary);
                            for line in &d.details {
                                ui.small(format!("• {line}"));
                            }
                            if let Some(ref hint) = d.install_hint {
                                ui.add_space(2.0);
                                ui.code(hint);
                            }
                        });
                        ui.add_space(4.0);
                    }
                });

            cols[1].vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.heading("Driver Setup Guide");
                    ui.selectable_value(&mut self.guide_os, GuideOs::Windows, "Windows");
                    ui.selectable_value(&mut self.guide_os, GuideOs::MacOs, "macOS");
                    ui.selectable_value(&mut self.guide_os, GuideOs::Linux, "Linux");
                });
                ui.add_space(6.0);
                let text = driver_guide(Some(self.guide_os.as_str()));
                egui::ScrollArea::vertical()
                    .id_salt("guide_scroll")
                    .show(ui, |ui| {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(text).monospace().size(12.0),
                                )
                                .wrap(),
                            );
                        });
                    });
            });
        });
    }
}

impl eframe::App for VirtMonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray_actions(ctx);
        // Keep tray menu clicks responsive even when the window is unfocused or hidden.
        ctx.request_repaint_after(Duration::from_millis(150));

        egui::CentralPanel::default().show(ctx, |ui| {
            self.draw_top_bar(ui, ctx);
            ui.add_space(8.0);
            match self.active_tab {
                Tab::Monitors => self.draw_monitors_tab(ui),
                Tab::Presets => self.draw_presets_tab(ui),
                Tab::Diagnostics => self.draw_diagnostics_tab(ui),
            }
        });
    }
}

fn yes_no(v: bool) -> &'static str {
    if v {
        "yes"
    } else {
        "no"
    }
}
