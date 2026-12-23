use crate::backend::{BackendCapabilities, BackendDiagnostic, DisplayBackend};
use crate::error::VirtMonError;
use crate::model::{
    BackendKind, MonitorId, MonitorStatus, VirtualMonitorConfig, VirtualMonitorInfo,
};
use crate::store;
use crate::Result;
use std::path::PathBuf;

/// Synthetic virtual display backend backed by a local JSON file.
///
/// Ideal for CI, development, UI/CLI prototyping, and testing on machines without
/// kernel/indirect display drivers installed.
pub struct MockBackend {
    state_path: Option<PathBuf>,
    monitors: Vec<VirtualMonitorInfo>,
    next_display_num: u32,
}

impl MockBackend {
    /// Creates an in-memory mock backend (does not touch the filesystem).
    pub fn in_memory() -> Self {
        Self {
            state_path: None,
            monitors: Vec::new(),
            next_display_num: 1,
        }
    }

    /// Creates a mock backend persisted to the platform config directory so CLI calls share state.
    pub fn persistent() -> Result<Self> {
        let path = store::default_state_path("mock_monitors.json");
        Self::with_state_path(path)
    }

    /// Creates a mock backend backed by a specific JSON file path.
    pub fn with_state_path(path: PathBuf) -> Result<Self> {
        let monitors = store::load_monitors(&path)?;
        let next_display_num = next_numeric_suffix(&monitors, "MOCK-");
        Ok(Self {
            state_path: Some(path),
            monitors,
            next_display_num,
        })
    }

    fn next_serial(&self) -> u32 {
        self.monitors
            .iter()
            .map(|m| m.config.serial_number)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    fn persist(&self) -> Result<()> {
        if let Some(ref path) = self.state_path {
            store::save_monitors(path, &self.monitors)?;
        }
        Ok(())
    }
}

impl DisplayBackend for MockBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities {
            supports_custom_modes: true,
            supports_hidpi: true,
            supports_positioning: true,
            supports_live_update: true,
            requires_driver_install: false,
            requires_elevated_privileges: false,
            uses_private_api: false,
            notes: "Synthetic in-memory/JSON backend for development and CI without kernel drivers."
                .to_string(),
        }
    }

    fn diagnose(&self) -> BackendDiagnostic {
        let mut details = vec!["Always available on Windows, macOS, and Linux.".to_string()];
        if let Some(ref path) = self.state_path {
            details.push(format!("State file: {}", path.display()));
        } else {
            details.push("Mode: ephemeral in-memory".to_string());
        }
        BackendDiagnostic {
            backend: BackendKind::Mock,
            available: true,
            summary: "Ready (synthetic mock backend)".to_string(),
            details,
            install_hint: None,
        }
    }

    fn list_monitors(&self) -> Result<Vec<VirtualMonitorInfo>> {
        Ok(self.monitors.clone())
    }

    fn create_monitor(&mut self, mut config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        let id = MonitorId::new();
        let os_display_id = format!("MOCK-{}", self.next_display_num);
        self.next_display_num += 1;

        if config.serial_number == 0
            || self
                .monitors
                .iter()
                .any(|m| m.config.serial_number == config.serial_number)
        {
            config.serial_number = self.next_serial();
        }

        let info = VirtualMonitorInfo {
            id,
            backend: BackendKind::Mock,
            status: MonitorStatus::Active,
            os_display_id: Some(os_display_id),
            config,
            note: Some(
                "Simulated monitor (not registered with OS WindowServer/DWM/DRM).".to_string(),
            ),
        };
        self.monitors.push(info.clone());
        self.persist()?;
        Ok(info)
    }

    fn update_monitor(
        &mut self,
        id: &MonitorId,
        config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        let entry = self
            .monitors
            .iter_mut()
            .find(|m| &m.id == id)
            .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;
        entry.config = config;
        entry.status = MonitorStatus::Active;
        let updated = entry.clone();
        self.persist()?;
        Ok(updated)
    }

    fn remove_monitor(&mut self, id: &MonitorId) -> Result<()> {
        let idx = self
            .monitors
            .iter()
            .position(|m| &m.id == id)
            .ok_or_else(|| VirtMonError::MonitorNotFound(id.to_string()))?;
        self.monitors.remove(idx);
        self.persist()?;
        Ok(())
    }

    fn remove_all(&mut self) -> Result<usize> {
        let count = self.monitors.len();
        self.monitors.clear();
        self.persist()?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::find_preset;

    #[test]
    fn mock_lifecycle_crud() {
        let mut backend = MockBackend::in_memory();
        let cfg = find_preset("16-9-1440p").unwrap().to_config(Some("Test".into()), None);
        let created = backend.create_monitor(cfg).unwrap();
        assert_eq!(backend.list_monitors().unwrap().len(), 1);

        let mut updated_cfg = created.config.clone();
        updated_cfg.width = 3840;
        updated_cfg.height = 2160;
        let updated = backend.update_monitor(&created.id, updated_cfg).unwrap();
        assert_eq!(updated.config.width, 3840);

        backend.remove_monitor(&created.id).unwrap();
        assert!(backend.list_monitors().unwrap().is_empty());
    }

    #[test]
    fn mock_assigns_unique_ids_and_serials_after_removal() {
        let mut backend = MockBackend::in_memory();
        let cfg = find_preset("16-9-1440p").unwrap().to_config(None, None);
        let m1 = backend.create_monitor(cfg.clone()).unwrap();
        let m2 = backend.create_monitor(cfg.clone()).unwrap();
        assert_ne!(m1.id, m2.id);
        assert_ne!(m1.os_display_id, m2.os_display_id);
        assert_ne!(m1.config.serial_number, m2.config.serial_number);

        backend.remove_monitor(&m1.id).unwrap();
        let m3 = backend.create_monitor(cfg).unwrap();
        assert_ne!(m2.os_display_id, m3.os_display_id);
        assert_ne!(m2.config.serial_number, m3.config.serial_number);
    }
}

fn next_numeric_suffix(monitors: &[VirtualMonitorInfo], prefix: &str) -> u32 {
    monitors
        .iter()
        .filter_map(|m| m.os_display_id.as_deref())
        .filter_map(|id| id.strip_prefix(prefix))
        .filter_map(|n| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}
