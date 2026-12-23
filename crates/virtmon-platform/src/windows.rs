//! Windows Indirect Display Driver (`IddCx`) backend.
//!
//! Supports two MIT-licensed Indirect Display Drivers on Windows 10/11:
//! 1. **VirtMonIddCx** (this repository's own UMDF 2 / IddCx driver in
//!    `drivers/windows/VirtMonIddCx/`). Reads monitor count and custom
//!    BetterDummy-style mode lists from `C:\ProgramData\VirtMon\iddcx_config.json`
//!    (override via `VIRTMON_IDDCX_CONFIG`).
//! 2. **MttVDD** (`VirtualDrivers/Virtual-Display-Driver`). Reads monitor count and
//!    resolutions from `C:\VirtualDisplayDriver\vdd_settings.xml` (override via
//!    `VIRTMON_VDD_SETTINGS`).

use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use virtmon_core::{
    store, BackendCapabilities, BackendDiagnostic, BackendKind, DisplayBackend, MonitorId,
    MonitorStatus, Result, VirtMonError, VirtualMonitorConfig, VirtualMonitorInfo,
};

/// Default JSON config path read by `drivers/windows/VirtMonIddCx/src/Driver.cpp`.
pub const DEFAULT_IDDCX_CONFIG_PATH: &str = r"C:\ProgramData\VirtMon\iddcx_config.json";
/// Default XML config path used by `VirtualDrivers/Virtual-Display-Driver`.
pub const DEFAULT_VDD_SETTINGS_PATH: &str = r"C:\VirtualDisplayDriver\vdd_settings.xml";
pub const WINGET_INSTALL_CMD: &str = "winget install --id=VirtualDrivers.Virtual-Display-Driver -e";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsDriverFlavor {
    /// This repo's custom MIT-licensed `VirtMonIddCx` driver (`Root\VirtMonIddCx`).
    VirtMonIddCx,
    /// Signed community `Virtual-Display-Driver` (`MttVDD`).
    MttVdd,
    /// Neither driver detected yet (configs are staged in VirtMon's config directory).
    None,
}

#[derive(Debug, Serialize)]
struct IddCxModeJson {
    width: u32,
    height: u32,
    refresh_hz: u32,
}

#[derive(Debug, Serialize)]
struct IddCxConfigJson {
    monitor_count: usize,
    modes: Vec<IddCxModeJson>,
}

pub struct WindowsIddCxBackend {
    state_path: PathBuf,
    iddcx_config_path: PathBuf,
    vdd_settings_path: PathBuf,
    monitors: Vec<VirtualMonitorInfo>,
}

impl WindowsIddCxBackend {
    pub fn new() -> Result<Self> {
        let state_path = store::default_state_path("windows_monitors.json");
        let iddcx_config_path = std::env::var("VIRTMON_IDDCX_CONFIG")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(DEFAULT_IDDCX_CONFIG_PATH));
        let vdd_settings_path = std::env::var("VIRTMON_VDD_SETTINGS")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from(DEFAULT_VDD_SETTINGS_PATH));
        let monitors = store::load_monitors(&state_path)?;
        Ok(Self {
            state_path,
            iddcx_config_path,
            vdd_settings_path,
            monitors,
        })
    }

    pub fn driver_dir(&self) -> Option<&Path> {
        self.vdd_settings_path.parent()
    }

    #[cfg(target_os = "windows")]
    pub fn detect_driver(&self) -> (WindowsDriverFlavor, Vec<String>) {
        use std::process::Command;

        let mut details = Vec::new();
        let mut found_virtmon = false;
        let mut found_mttvdd = self.vdd_settings_path.exists()
            || self.driver_dir().map(|d| d.exists()).unwrap_or(false);

        if self.iddcx_config_path.exists() {
            details.push(format!(
                "Found VirtMonIddCx config file: {}",
                self.iddcx_config_path.display()
            ));
        }
        if found_mttvdd {
            details.push(format!(
                "Found MttVDD path: {}",
                self.vdd_settings_path.display()
            ));
        }

        if let Ok(output) = Command::new("pnputil").arg("/enum-drivers").output() {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let lower = stdout.to_ascii_lowercase();
            if lower.contains("virtmoniddcx") {
                found_virtmon = true;
                details.push("Detected VirtMonIddCx driver in Windows Driver Store.".to_string());
            }
            if lower.contains("mttvdd")
                || lower.contains("virtualdisplaydriver")
                || lower.contains("iddsampledriver")
            {
                found_mttvdd = true;
                details.push("Detected MttVDD / IddSampleDriver in Windows Driver Store.".to_string());
            }
        }

        if !found_virtmon && crate::windows_installer::is_virtmon_adapter_present() {
            details.push(
                "WARNING: Orphan Root\\VirtMonIddCx device node exists, but driver is NOT installed in Driver Store (check C:\\ProgramData\\VirtMon\\install.log)."
                    .to_string(),
            );
        }

        let flavor = if found_virtmon {
            WindowsDriverFlavor::VirtMonIddCx
        } else if found_mttvdd {
            WindowsDriverFlavor::MttVdd
        } else {
            details.push(
                "No IddCx virtual display driver detected yet. Build drivers/windows/VirtMonIddCx (MIT) or install signed MttVDD."
                    .to_string(),
            );
            WindowsDriverFlavor::None
        };

        (flavor, details)
    }

    #[cfg(not(target_os = "windows"))]
    pub fn detect_driver(&self) -> (WindowsDriverFlavor, Vec<String>) {
        (
            WindowsDriverFlavor::None,
            vec!["Not running on Windows. Run this binary on Windows 10/11 with VirtMonIddCx or MttVDD installed.".to_string()],
        )
    }

    fn collect_unique_modes(&self) -> Vec<(u32, u32, u32)> {
        let mut resolutions: Vec<(u32, u32, u32)> = Vec::new();
        for m in &self.monitors {
            let hz = m.config.refresh_rate_hz.round().clamp(1.0, 500.0) as u32;
            resolutions.push((m.config.width, m.config.height, hz));
            for mode in &m.config.modes {
                let mhz = mode.refresh_rate_hz.round().clamp(1.0, 500.0) as u32;
                resolutions.push((mode.width, mode.height, mhz));
            }
        }
        resolutions.sort_unstable_by(|a, b| (b.0 * b.1, b.2).cmp(&(a.0 * a.1, a.2)));
        resolutions.dedup();
        resolutions
    }

    /// Generates `iddcx_config.json` matching `drivers/windows/VirtMonIddCx/src/Driver.cpp`.
    pub fn render_iddcx_config_json(&self) -> Result<String> {
        let modes = self
            .collect_unique_modes()
            .into_iter()
            .map(|(width, height, refresh_hz)| IddCxModeJson {
                width,
                height,
                refresh_hz,
            })
            .collect();
        let cfg = IddCxConfigJson {
            monitor_count: self.monitors.len(),
            modes,
        };
        Ok(serde_json::to_string_pretty(&cfg)?)
    }

    /// Generates `vdd_settings.xml` for compatibility with `VirtualDrivers/Virtual-Display-Driver`.
    pub fn render_vdd_settings_xml(&self) -> String {
        let resolutions = self.collect_unique_modes();

        let mut xml = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        xml.push_str("<!-- Generated by VirtMon (MIT License) -->\n");
        xml.push_str("<vdd_settings>\n");
        xml.push_str("  <monitors>\n");
        xml.push_str(&format!("    <count>{}</count>\n", self.monitors.len()));
        xml.push_str("  </monitors>\n");
        xml.push_str("  <gpu>\n");
        xml.push_str("    <friendlyname>default</friendlyname>\n");
        xml.push_str("  </gpu>\n");
        xml.push_str("  <global>\n");
        xml.push_str("    <g_refresh_rate>60</g_refresh_rate>\n");
        xml.push_str("  </global>\n");
        xml.push_str("  <resolutions>\n");
        for (w, h, hz) in &resolutions {
            xml.push_str("    <resolution>\n");
            xml.push_str(&format!("      <width>{w}</width>\n"));
            xml.push_str(&format!("      <height>{h}</height>\n"));
            xml.push_str(&format!("      <refresh_rate>{hz}</refresh_rate>\n"));
            xml.push_str("    </resolution>\n");
        }
        xml.push_str("  </resolutions>\n");
        xml.push_str("  <options>\n");
        xml.push_str("    <CustomEdid>false</CustomEdid>\n");
        xml.push_str("    <PreventSpoof>false</PreventSpoof>\n");
        xml.push_str("    <EdidCeaOverride>false</EdidCeaOverride>\n");
        xml.push_str("    <HardwareCursor>true</HardwareCursor>\n");
        xml.push_str("    <SDR10bit>false</SDR10bit>\n");
        xml.push_str("    <HDRPlus>false</HDRPlus>\n");
        xml.push_str("  </options>\n");
        xml.push_str("</vdd_settings>\n");
        xml
    }

    fn sync_driver_configs(&self) -> Result<Option<String>> {
        store::save_monitors(&self.state_path, &self.monitors)?;
        let iddcx_json = self.render_iddcx_config_json()?;
        let vdd_xml = self.render_vdd_settings_xml();

        // Always stage both configs in VirtMon's config directory for inspection/packaging.
        let staged_json = store::default_state_path("iddcx_config.json");
        let staged_xml = store::default_state_path("vdd_settings.xml");
        if let Some(parent) = staged_json.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&staged_json, &iddcx_json)?;
        fs::write(&staged_xml, &vdd_xml)?;

        if cfg!(target_os = "windows") {
            let (flavor, _) = self.detect_driver();
            match flavor {
                WindowsDriverFlavor::VirtMonIddCx => {
                    if let Some(parent) = self.iddcx_config_path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&self.iddcx_config_path, &iddcx_json)?;
                    let restart_note = crate::windows_installer::restart_virtmon_adapter()
                        .unwrap_or_else(|| {
                            "Restart/re-enable the VirtMon Virtual Display Adapter in Device Manager to apply."
                                .to_string()
                        });
                    return Ok(Some(format!(
                        "Updated VirtMonIddCx config at {}. {restart_note}",
                        self.iddcx_config_path.display()
                    )));
                }
                WindowsDriverFlavor::MttVdd => {
                    if let Some(dir) = self.driver_dir() {
                        if dir.exists() {
                            fs::write(&self.vdd_settings_path, &vdd_xml)?;
                            return Ok(Some(format!(
                                "Updated MttVDD config at {}. Reload the Virtual Display Driver to apply.",
                                self.vdd_settings_path.display()
                            )));
                        }
                    }
                }
                WindowsDriverFlavor::None => {}
            }
        }

        Ok(Some(format!(
            "No driver installed yet. Staged iddcx_config.json at {}. Build drivers/windows/VirtMonIddCx (MIT) or install signed MttVDD: {}",
            staged_json.display(),
            WINGET_INSTALL_CMD
        )))
    }

    fn next_display_num(&self) -> u32 {
        self.monitors
            .iter()
            .filter_map(|m| m.os_display_id.as_deref())
            .filter_map(|id| id.strip_prefix("VDD-"))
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

impl Default for WindowsIddCxBackend {
    fn default() -> Self {
        Self::new().expect("default WindowsIddCxBackend state directory")
    }
}

impl DisplayBackend for WindowsIddCxBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::WindowsIddCx
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            supports_custom_modes: true,
            supports_hidpi: true,
            supports_positioning: true,
            supports_live_update: false,
            requires_driver_install: true,
            requires_elevated_privileges: true,
            uses_private_api: false,
            notes: "Supports VirtMon's built-in MIT-licensed VirtMonIddCx driver (drivers/windows/VirtMonIddCx) \
                    and the signed community MttVDD driver."
                .to_string(),
        }
    }

    fn diagnose(&self) -> BackendDiagnostic {
        let (flavor, mut details) = self.detect_driver();
        details.push(format!(
            "VirtMonIddCx config: {}",
            self.iddcx_config_path.display()
        ));
        details.push(format!(
            "MttVDD fallback XML: {}",
            self.vdd_settings_path.display()
        ));
        details.push(format!(
            "Embedded driver inside this binary: {} ({} bytes)",
            if crate::windows_installer::has_embedded_driver() {
                "yes"
            } else {
                "no"
            },
            crate::windows_installer::embedded_driver_size_bytes()
        ));
        details.push(
            "For open-source GitHub releases, VirtMonIddCx can be signed for free via SignPath Foundation."
                .to_string(),
        );

        let (available, summary, install_hint) = match flavor {
            WindowsDriverFlavor::VirtMonIddCx => (
                true,
                "Ready (VirtMonIddCx driver detected)".to_string(),
                None,
            ),
            WindowsDriverFlavor::MttVdd => (
                true,
                "Ready (MttVDD driver detected)".to_string(),
                None,
            ),
            WindowsDriverFlavor::None => (
                false,
                "Driver missing (build drivers/windows/VirtMonIddCx or install signed MttVDD)".to_string(),
                Some(format!(
                    "pwsh drivers/windows/build.ps1 -TestSign   OR   {WINGET_INSTALL_CMD}"
                )),
            ),
        };

        BackendDiagnostic {
            backend: BackendKind::WindowsIddCx,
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
        if !cfg!(target_os = "windows") {
            return Err(VirtMonError::BackendUnavailable {
                backend: self.kind().to_string(),
                reason: "Windows IddCx backend can only run on Windows".to_string(),
            });
        }

        let (flavor, _) = self.detect_driver();
        let status = match flavor {
            WindowsDriverFlavor::None => MonitorStatus::Disconnected,
            _ => MonitorStatus::PendingReload,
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
        let mut info = VirtualMonitorInfo {
            id: MonitorId::new(),
            backend: BackendKind::WindowsIddCx,
            status,
            os_display_id: Some(format!("VDD-{display_num}")),
            config,
            note: None,
        };
        self.monitors.push(info.clone());
        let note = self.sync_driver_configs()?;
        info.note = note.clone();
        if let Some(last) = self.monitors.last_mut() {
            last.note = note;
        }
        store::save_monitors(&self.state_path, &self.monitors)?;
        Ok(info)
    }

    fn update_monitor(
        &mut self,
        id: &MonitorId,
        config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        let (flavor, _) = self.detect_driver();
        let pos = self
            .monitors
            .iter()
            .position(|m| &m.id == id)
            .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;

        self.monitors[pos].config = config;
        self.monitors[pos].status = match flavor {
            WindowsDriverFlavor::None => MonitorStatus::Disconnected,
            _ => MonitorStatus::PendingReload,
        };

        let note = self.sync_driver_configs()?;
        self.monitors[pos].note = note;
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
        let _ = self.sync_driver_configs()?;
        Ok(())
    }

    fn remove_all(&mut self) -> Result<usize> {
        let count = self.monitors.len();
        self.monitors.clear();
        let _ = self.sync_driver_configs()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use virtmon_core::presets::find_preset;

    fn sample_backend() -> WindowsIddCxBackend {
        let mut backend = WindowsIddCxBackend {
            state_path: PathBuf::from("test_win.json"),
            iddcx_config_path: PathBuf::from("nonexistent_iddcx_config.json"),
            vdd_settings_path: PathBuf::from("nonexistent_vdd_settings.xml"),
            monitors: Vec::new(),
        };
        let cfg = find_preset("16-9-1440p").unwrap().to_config(None, None);
        backend.monitors.push(VirtualMonitorInfo {
            id: MonitorId::new(),
            backend: BackendKind::WindowsIddCx,
            status: MonitorStatus::PendingReload,
            os_display_id: Some("VDD-1".into()),
            config: cfg,
            note: None,
        });
        backend
    }

    #[test]
    fn generates_valid_vdd_xml() {
        let backend = sample_backend();
        let xml = backend.render_vdd_settings_xml();
        assert!(xml.contains("<count>1</count>"));
        assert!(xml.contains("<width>2560</width>"));
        assert!(xml.contains("<height>1440</height>"));
        assert!(xml.contains("<width>5120</width>"));
    }

    #[test]
    fn generates_valid_iddcx_json() {
        let backend = sample_backend();
        let json = backend.render_iddcx_config_json().unwrap();
        assert!(json.contains("\"monitor_count\": 1"));
        assert!(json.contains("\"width\": 2560"));
        assert!(json.contains("\"height\": 1440"));
        assert!(json.contains("\"refresh_hz\": 60"));
    }
}
