use crate::backend::{BackendCapabilities, BackendDiagnostic, DisplayBackend};
use crate::error::VirtMonError;
use crate::model::{BackendKind, MonitorId, VirtualMonitorConfig, VirtualMonitorInfo};
use crate::presets::find_preset;
use crate::Result;

/// High-level facade coordinating validation, preset expansion, and backend operations.
pub struct MonitorManager {
    backend: Box<dyn DisplayBackend>,
}

impl MonitorManager {
    pub fn new(backend: Box<dyn DisplayBackend>) -> Self {
        Self { backend }
    }

    pub fn backend_kind(&self) -> BackendKind {
        self.backend.kind()
    }

    pub fn capabilities(&self) -> BackendCapabilities {
        self.backend.capabilities()
    }

    pub fn diagnose(&self) -> BackendDiagnostic {
        self.backend.diagnose()
    }

    pub fn list(&self) -> Result<Vec<VirtualMonitorInfo>> {
        self.backend.list_monitors()
    }

    pub fn create(&mut self, config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        self.backend.create_monitor(config)
    }

    /// Creates a virtual monitor from a BetterDummy-style preset ID with optional overrides.
    pub fn create_from_preset(
        &mut self,
        preset_id: &str,
        name: Option<String>,
        refresh_rate_hz: Option<f64>,
        hidpi_override: Option<bool>,
    ) -> Result<VirtualMonitorInfo> {
        let preset = find_preset(preset_id)
            .ok_or_else(|| VirtMonError::PresetNotFound(preset_id.to_string()))?;
        let mut config = preset.to_config(name, refresh_rate_hz);
        if let Some(hidpi) = hidpi_override {
            config.hidpi = hidpi;
            config.scale = if hidpi { 2.0 } else { 1.0 };
            config.modes = preset.generate_modes(config.refresh_rate_hz, hidpi);
        }
        self.create(config)
    }

    pub fn update(
        &mut self,
        id: &MonitorId,
        config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo> {
        config.validate()?;
        self.backend.update_monitor(id, config)
    }

    pub fn remove(&mut self, id: &MonitorId) -> Result<()> {
        self.backend.remove_monitor(id)
    }

    /// Resolves a monitor by full UUID or short prefix (convenient for CLI usage).
    pub fn resolve_id(&self, prefix: &str) -> Result<MonitorId> {
        let needle = prefix.trim().to_ascii_lowercase();
        let monitors = self.list()?;
        let matches: Vec<_> = monitors
            .into_iter()
            .filter(|m| {
                m.id.to_string().to_ascii_lowercase().starts_with(&needle)
                    || m.os_display_id
                        .as_deref()
                        .map(|d| d.eq_ignore_ascii_case(&needle))
                        .unwrap_or(false)
                    || m.config.name.eq_ignore_ascii_case(&needle)
            })
            .collect();

        match matches.len() {
            0 => Err(VirtMonError::MonitorNotFound(prefix.to_string())),
            1 => Ok(matches[0].id.clone()),
            _ => Err(VirtMonError::InvalidConfig(format!(
                "identifier '{prefix}' matches multiple monitors; provide a longer ID prefix"
            ))),
        }
    }

    pub fn remove_all(&mut self) -> Result<usize> {
        self.backend.remove_all()
    }

    pub fn swap_backend(&mut self, backend: Box<dyn DisplayBackend>) {
        self.backend = backend;
    }
}
