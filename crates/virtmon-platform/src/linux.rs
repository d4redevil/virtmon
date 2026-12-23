//! Linux virtual monitor backends covering all major display stack options:
//!
//! 1. **VKMS (`linux-vkms`)** — Upstream Linux kernel Virtual Kernel Mode Setting driver.
//!    Best modern kernel-level choice for both Wayland and X11; no DKMS required.
//! 2. **EVDI (`linux-evdi`)** — DisplayLink's out-of-tree DKMS module (`evdi-dkms`).
//!    Best if you later want raw framebuffer capture/streaming via `libevdi`.
//! 3. **Wayland Headless (`linux-wayland-headless`)** — Native GPU-accelerated virtual
//!    outputs directly inside Sway (`swaymsg create_output`), Hyprland
//!    (`hyprctl output create headless`), KDE KWin (`kscreen-doctor`), or GNOME Mutter.
//! 4. **X11 Dummy (`linux-x11-dummy`)** — Legacy Xorg `xf86-video-dummy` config generation
//!    and `xrandr` mode helpers for disconnected outputs.

use std::path::Path;
use std::path::PathBuf;
use virtmon_core::{
    store, BackendCapabilities, BackendDiagnostic, BackendKind, DisplayBackend, MonitorId,
    MonitorStatus, Result, VirtMonError, VirtualMonitorConfig, VirtualMonitorInfo,
};

#[cfg(target_os = "linux")]
use std::process::Command;

/// Shared Linux backend parameterized by the selected Linux strategy.
pub struct LinuxBackend {
    kind: BackendKind,
    state_path: PathBuf,
    monitors: Vec<VirtualMonitorInfo>,
}

impl LinuxBackend {
    pub fn new(kind: BackendKind) -> Result<Self> {
        let filename = format!("{}.json", kind.as_str());
        let state_path = store::default_state_path(&filename);
        let monitors = store::load_monitors(&state_path)?;
        Ok(Self {
            kind,
            state_path,
            monitors,
        })
    }

    pub fn vkms() -> Result<Self> {
        Self::new(BackendKind::LinuxVkms)
    }

    pub fn evdi() -> Result<Self> {
        Self::new(BackendKind::LinuxEvdi)
    }

    pub fn wayland_headless() -> Result<Self> {
        Self::new(BackendKind::LinuxWaylandHeadless)
    }

    pub fn x11_dummy() -> Result<Self> {
        Self::new(BackendKind::LinuxX11Dummy)
    }

    fn detect_availability(&self) -> (bool, Vec<String>, Option<String>) {
        if !cfg!(target_os = "linux") {
            return (
                false,
                vec![format!(
                    "{} is only runnable on Linux.",
                    self.kind.display_name()
                )],
                None,
            );
        }

        match self.kind {
            BackendKind::LinuxVkms => {
                let loaded = Path::new("/sys/module/vkms").exists();
                let configfs = Path::new("/sys/kernel/config/vkms").exists();
                let mut details = vec![
                    format!("Module /sys/module/vkms loaded: {loaded}"),
                    format!("ConfigFS /sys/kernel/config/vkms available: {configfs}"),
                    "Upstream Linux kernel module — works with both Wayland and X11.".to_string(),
                ];
                if !loaded {
                    details.push("Load with: sudo modprobe vkms".to_string());
                }
                (
                    loaded,
                    details,
                    if loaded {
                        None
                    } else {
                        Some("sudo modprobe vkms".to_string())
                    },
                )
            }
            BackendKind::LinuxEvdi => {
                let loaded = Path::new("/sys/module/evdi").exists();
                let details = vec![
                    format!("Module /sys/module/evdi loaded: {loaded}"),
                    "Out-of-tree DKMS module originally by DisplayLink; exposes framebuffers to libevdi."
                        .to_string(),
                ];
                (
                    loaded,
                    details,
                    if loaded {
                        None
                    } else {
                        Some(
                            "Install evdi-dkms (e.g. sudo apt install evdi-dkms) and run: sudo modprobe evdi initial_device_count=2"
                                .to_string(),
                        )
                    },
                )
            }
            BackendKind::LinuxWaylandHeadless => {
                let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
                let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
                let sway = std::env::var("SWAYSOCK").is_ok();
                let hypr = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok();
                let available = wayland_display.is_some();
                let mut details = vec![
                    format!(
                        "WAYLAND_DISPLAY: {}",
                        wayland_display.as_deref().unwrap_or("<unset>")
                    ),
                    format!("XDG_CURRENT_DESKTOP: {desktop}"),
                    format!("Sway IPC detected: {sway}"),
                    format!("Hyprland IPC detected: {hypr}"),
                    "Native Wayland headless outputs are GPU-accelerated and require no kernel module."
                        .to_string(),
                ];
                if !sway && !hypr {
                    details.push(
                        "On GNOME Mutter use gnome-remote-desktop/virtual-monitor API; on KDE Plasma use kscreen-doctor."
                            .to_string(),
                    );
                }
                (
                    available,
                    details,
                    if available {
                        None
                    } else {
                        Some("Run inside a Wayland session (Sway, Hyprland, KDE KWin, or GNOME Mutter).".to_string())
                    },
                )
            }
            BackendKind::LinuxX11Dummy => {
                let display = std::env::var("DISPLAY").ok();
                let available = display.is_some();
                let details = vec![
                    format!("DISPLAY: {}", display.as_deref().unwrap_or("<unset>")),
                    "Generates xrandr modelines and xf86-video-dummy Xorg configuration snippets."
                        .to_string(),
                ];
                (
                    available,
                    details,
                    if available {
                        None
                    } else {
                        Some("Install xserver-xorg-video-dummy and run inside an X11 session.".to_string())
                    },
                )
            }
            _ => (false, vec![], None),
        }
    }

    /// Generates an `xf86-video-dummy` `/etc/X11/xorg.conf.d/20-virtmon-dummy.conf` snippet.
    pub fn generate_xorg_dummy_conf(config: &VirtualMonitorConfig) -> String {
        let mut modes_line = format!("\"{}x{}\"", config.width, config.height);
        for m in config.modes.iter().take(12) {
            if m.width != config.width || m.height != config.height {
                modes_line.push_str(&format!(" \"{}x{}\"", m.width, m.height));
            }
        }
        format!(
            r#"# Generated by VirtMon for X11 xf86-video-dummy
Section "Device"
    Identifier  "VirtMonDummyDevice"
    Driver      "dummy"
    VideoRam    256000
EndSection

Section "Monitor"
    Identifier  "VirtMonDummyMonitor"
    HorizSync   28.0-240.0
    VertRefresh 48.0-240.0
EndSection

Section "Screen"
    Identifier  "VirtMonDummyScreen"
    Device      "VirtMonDummyDevice"
    Monitor     "VirtMonDummyMonitor"
    DefaultDepth 24
    SubSection "Display"
        Depth   24
        Modes   {modes_line}
    EndSubSection
EndSection
"#
        )
    }

    /// Generates an approximate `xrandr` command hint for adding a mode on X11.
    pub fn generate_xrandr_hint(output_name: &str, config: &VirtualMonitorConfig) -> String {
        let mode_name = format!("{}x{}_{:.0}", config.width, config.height, config.refresh_rate_hz);
        format!(
            "cvt {} {} {:.0} && xrandr --addmode {} {}",
            config.width, config.height, config.refresh_rate_hz, output_name, mode_name
        )
    }

    #[cfg(target_os = "linux")]
    fn try_apply_wayland_create(&self, config: &VirtualMonitorConfig) -> Option<String> {
        if std::env::var("SWAYSOCK").is_ok() {
            if Command::new("swaymsg").arg("create_output").status().is_ok() {
                return Some(format!(
                    "Created Sway headless output. Set mode via: swaymsg output HEADLESS-1 mode {}x{}@{:.0}Hz scale {:.2}",
                    config.width, config.height, config.refresh_rate_hz, config.scale
                ));
            }
        }
        if std::env::var("HYPRLAND_INSTANCE_SIGNATURE").is_ok() {
            if Command::new("hyprctl")
                .args(["output", "create", "headless", &config.name])
                .status()
                .is_ok()
            {
                return Some(format!(
                    "Created Hyprland headless output '{}'. Configure via: hyprctl keyword monitor \"{},{}x{}@{:.0},{}x{},{:.2}\"",
                    config.name,
                    config.name,
                    config.width,
                    config.height,
                    config.refresh_rate_hz,
                    config.position.x,
                    config.position.y,
                    config.scale
                ));
            }
        }
        None
    }

    #[cfg(not(target_os = "linux"))]
    fn try_apply_wayland_create(&self, _config: &VirtualMonitorConfig) -> Option<String> {
        None
    }

    fn next_display_num(&self) -> u32 {
        let prefix = format!("{}-", self.kind.as_str().to_ascii_uppercase());
        self.monitors
            .iter()
            .filter_map(|m| m.os_display_id.as_deref())
            .filter_map(|id| id.strip_prefix(&prefix))
            .filter_map(|n| n.parse::<u32>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    fn next_serial(&self) -> u32 {
        self.monitors
            .iter()
            .map(|m| m.config.serial_number)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }
}

impl DisplayBackend for LinuxBackend {
    fn kind(&self) -> BackendKind {
        self.kind
    }

    fn capabilities(&self) -> BackendCapabilities {
        match self.kind {
            BackendKind::LinuxVkms => BackendCapabilities {
                supports_custom_modes: true,
                supports_hidpi: true,
                supports_positioning: true,
                supports_live_update: true,
                requires_driver_install: false,
                requires_elevated_privileges: true,
                uses_private_api: false,
                notes: "Upstream Linux kernel VKMS module (CPU-rendered DRM/KMS device). Load with `sudo modprobe vkms`."
                    .to_string(),
            },
            BackendKind::LinuxEvdi => BackendCapabilities {
                supports_custom_modes: true,
                supports_hidpi: true,
                supports_positioning: true,
                supports_live_update: true,
                requires_driver_install: true,
                requires_elevated_privileges: true,
                uses_private_api: false,
                notes: "Requires evdi-dkms kernel module. Exposes raw framebuffers for custom capture/streaming pipelines."
                    .to_string(),
            },
            BackendKind::LinuxWaylandHeadless => BackendCapabilities {
                supports_custom_modes: true,
                supports_hidpi: true,
                supports_positioning: true,
                supports_live_update: true,
                requires_driver_install: false,
                requires_elevated_privileges: false,
                uses_private_api: false,
                notes: "GPU-accelerated virtual outputs inside Wayland compositors (Sway, Hyprland, KDE KWin, GNOME Mutter)."
                    .to_string(),
            },
            BackendKind::LinuxX11Dummy => BackendCapabilities {
                supports_custom_modes: true,
                supports_hidpi: false,
                supports_positioning: true,
                supports_live_update: true,
                requires_driver_install: true,
                requires_elevated_privileges: false,
                uses_private_api: false,
                notes: "Legacy Xorg `xf86-video-dummy` / `xrandr` backend (X11 only, no Wayland support)."
                    .to_string(),
            },
            _ => BackendCapabilities {
                supports_custom_modes: false,
                supports_hidpi: false,
                supports_positioning: false,
                supports_live_update: false,
                requires_driver_install: false,
                requires_elevated_privileges: false,
                uses_private_api: false,
                notes: String::new(),
            },
        }
    }

    fn diagnose(&self) -> BackendDiagnostic {
        let (available, details, install_hint) = self.detect_availability();
        let summary = if available {
            format!("Ready ({})", self.kind.display_name())
        } else {
            format!("Unavailable ({})", self.kind.display_name())
        };
        BackendDiagnostic {
            backend: self.kind,
            available,
            summary,
            details,
            install_hint,
        }
    }

    fn list_monitors(&self) -> Result<Vec<VirtualMonitorInfo>> {
        Ok(self.monitors.clone())
    }

    fn create_monitor(&mut self, mut config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        if !cfg!(target_os = "linux") {
            return Err(VirtMonError::BackendUnavailable {
                backend: self.kind.to_string(),
                reason: format!("{} is only available on Linux", self.kind.display_name()),
            });
        }

        let (available, _, hint) = self.detect_availability();
        let (status, note) = match self.kind {
            BackendKind::LinuxWaylandHeadless if available => {
                if let Some(msg) = self.try_apply_wayland_create(&config) {
                    (MonitorStatus::Active, Some(msg))
                } else {
                    (
                        MonitorStatus::PendingReload,
                        Some("Wayland session detected. Apply this output via your compositor's IPC (e.g. kscreen-doctor or Mutter D-Bus).".to_string()),
                    )
                }
            }
            BackendKind::LinuxX11Dummy => {
                let conf = Self::generate_xorg_dummy_conf(&config);
                let conf_path = store::default_state_path("20-virtmon-dummy.conf");
                let _ = std::fs::write(&conf_path, conf);
                (
                    MonitorStatus::PendingReload,
                    Some(format!(
                        "Wrote Xorg dummy config to {}. Hint: {}",
                        conf_path.display(),
                        Self::generate_xrandr_hint("VIRTUAL1", &config)
                    )),
                )
            }
            _ if available => (
                MonitorStatus::Active,
                Some(format!("Registered with {} state store.", self.kind.display_name())),
            ),
            _ => (
                MonitorStatus::PendingReload,
                hint.or_else(|| Some("Kernel module not yet loaded.".to_string())),
            ),
        };

        let display_num = self.next_display_num();
        if config.serial_number == 0
            || self
                .monitors
                .iter()
                .any(|m| m.config.serial_number == config.serial_number)
        {
            config.serial_number = self.next_serial();
        }
        let info = VirtualMonitorInfo {
            id: MonitorId::new(),
            backend: self.kind,
            status,
            os_display_id: Some(format!(
                "{}-{display_num}",
                self.kind.as_str().to_ascii_uppercase()
            )),
            config,
            note,
        };
        self.monitors.push(info.clone());
        store::save_monitors(&self.state_path, &self.monitors)?;
        Ok(info)
    }

    fn update_monitor(
        &mut self,
        id: &MonitorId,
        config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        let pos = self
            .monitors
            .iter()
            .position(|m| &m.id == id)
            .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;
        self.monitors[pos].config = config;
        let updated = self.monitors[pos].clone();
        store::save_monitors(&self.state_path, &self.monitors)?;
        Ok(updated)
    }

    fn remove_monitor(&mut self, id: &MonitorId) -> Result<()> {
        let idx = self
            .monitors
            .iter()
            .position(|m| &m.id == id)
            .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;
        self.monitors.remove(idx);
        store::save_monitors(&self.state_path, &self.monitors)?;
        Ok(())
    }

    fn remove_all(&mut self) -> Result<usize> {
        let count = self.monitors.len();
        self.monitors.clear();
        store::save_monitors(&self.state_path, &self.monitors)?;
        Ok(count)
    }
}
