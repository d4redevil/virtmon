use crate::icon::generate_monitor_icon_rgba;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use virtmon_core::VirtualMonitorInfo;

const ID_SHOW: &str = "show";
const ID_HIDE: &str = "hide";
const ID_REMOVE_ALL: &str = "remove_all";
const ID_QUIT: &str = "quit";
const PREFIX_QUICK_CREATE: &str = "quick:";
const PREFIX_REMOVE: &str = "remove:";

const QUICK_PRESETS: &[(&str, &str)] = &[
    ("16-9-1080p", "16:9 Full HD (1080p HiDPI)"),
    ("16-9-1440p", "16:9 QHD (1440p / 5K HiDPI)"),
    ("16-9-4k", "16:9 4K UHD"),
    ("16-10-1600p", "16:10 WQXGA (2560×1600)"),
    ("21-9-uwqhd", "21:9 Ultrawide (3440×1440)"),
    ("9-16-1080x1920", "9:16 Vertical (1080×1920)"),
];

/// Events emitted by the cross-platform system tray icon to the GUI state loop.
#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    HideWindow,
    QuickCreatePreset(String),
    RemoveMonitor(String),
    RemoveAll,
    Quit,
}

/// Manages the OS system tray icon and dynamic context menu across Windows, macOS, and Linux.
pub struct SystemTray {
    tray: TrayIcon,
}

impl SystemTray {
    pub fn new(monitors: &[VirtualMonitorInfo]) -> Result<Self, String> {
        let (rgba, w, h) = generate_monitor_icon_rgba();
        let icon = Icon::from_rgba(rgba, w, h).map_err(|e| e.to_string())?;
        let menu = build_menu(monitors);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("VirtMon — Virtual Monitor Manager")
            .with_icon(icon)
            .build()
            .map_err(|e| e.to_string())?;

        Ok(Self { tray })
    }

    /// Refreshes the tray context menu and tooltip whenever the monitor list changes.
    pub fn refresh(&mut self, monitors: &[VirtualMonitorInfo]) {
        let menu = build_menu(monitors);
        self.tray.set_menu(Some(Box::new(menu)));
        let tooltip = if monitors.is_empty() {
            "VirtMon — No active virtual monitors".to_string()
        } else {
            format!("VirtMon — {} virtual monitor(s)", monitors.len())
        };
        let _ = self.tray.set_tooltip(Some(tooltip));
    }

    /// Polls pending tray menu and icon click events without blocking the UI thread.
    pub fn poll_actions() -> Vec<TrayAction> {
        let mut actions = Vec::new();

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if let Some(action) = parse_menu_id(event.id()) {
                actions.push(action);
            }
        }

        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    actions.push(TrayAction::ShowWindow);
                }
                _ => {}
            }
        }

        actions
    }
}

fn build_menu(monitors: &[VirtualMonitorInfo]) -> Menu {
    let menu = Menu::new();

    let show_item = MenuItem::with_id(ID_SHOW, "Open VirtMon", true, None);
    let hide_item = MenuItem::with_id(ID_HIDE, "Hide to Tray", true, None);
    let _ = menu.append(&show_item);
    let _ = menu.append(&hide_item);
    let _ = menu.append(&PredefinedMenuItem::separator());

    // Quick-create submenu with popular BetterDummy-style presets.
    let quick_menu = Submenu::new("Quick Create Virtual Monitor", true);
    for &(preset_id, label) in QUICK_PRESETS {
        let item = MenuItem::with_id(format!("{PREFIX_QUICK_CREATE}{preset_id}"), label, true, None);
        let _ = quick_menu.append(&item);
    }
    let _ = menu.append(&quick_menu);

    // Active monitors submenu.
    let active_label = format!("Active Monitors ({})", monitors.len());
    let active_menu = Submenu::new(active_label, true);
    if monitors.is_empty() {
        let none = MenuItem::new("No active virtual monitors", false, None);
        let _ = active_menu.append(&none);
    } else {
        for m in monitors {
            let label = format!(
                "{} — {}x{}@{:.0}Hz{}",
                m.config.name,
                m.config.width,
                m.config.height,
                m.config.refresh_rate_hz,
                if m.config.hidpi { " [HiDPI]" } else { "" }
            );
            let sub = Submenu::new(label, true);
            let remove_item = MenuItem::with_id(
                format!("{PREFIX_REMOVE}{}", m.id),
                "Remove Monitor",
                true,
                None,
            );
            let _ = sub.append(&remove_item);
            let _ = active_menu.append(&sub);
        }
    }
    let _ = menu.append(&active_menu);

    let remove_all = MenuItem::with_id(
        ID_REMOVE_ALL,
        "Remove All Monitors",
        !monitors.is_empty(),
        None,
    );
    let _ = menu.append(&remove_all);
    let _ = menu.append(&PredefinedMenuItem::separator());

    let quit_item = MenuItem::with_id(ID_QUIT, "Quit VirtMon", true, None);
    let _ = menu.append(&quit_item);

    menu
}

fn parse_menu_id(id: &MenuId) -> Option<TrayAction> {
    let raw = id.as_ref();
    if raw == ID_SHOW {
        Some(TrayAction::ShowWindow)
    } else if raw == ID_HIDE {
        Some(TrayAction::HideWindow)
    } else if raw == ID_REMOVE_ALL {
        Some(TrayAction::RemoveAll)
    } else if raw == ID_QUIT {
        Some(TrayAction::Quit)
    } else if let Some(preset) = raw.strip_prefix(PREFIX_QUICK_CREATE) {
        Some(TrayAction::QuickCreatePreset(preset.to_string()))
    } else if let Some(monitor_id) = raw.strip_prefix(PREFIX_REMOVE) {
        Some(TrayAction::RemoveMonitor(monitor_id.to_string()))
    } else {
        None
    }
}
