use crate::model::{BackendKind, MonitorId, VirtualMonitorConfig, VirtualMonitorInfo};
use crate::Result;
use serde::{Deserialize, Serialize};

/// Feature matrix reported by each OS display backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendCapabilities {
    pub supports_custom_modes: bool,
    pub supports_hidpi: bool,
    pub supports_positioning: bool,
    pub supports_live_update: bool,
    pub requires_driver_install: bool,
    pub requires_elevated_privileges: bool,
    pub uses_private_api: bool,
    pub notes: String,
}

/// Diagnostic probe result for a platform backend (`virtmon doctor` / GUI Diagnostics).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackendDiagnostic {
    pub backend: BackendKind,
    pub available: bool,
    pub summary: String,
    pub details: Vec<String>,
    pub install_hint: Option<String>,
}

/// Unified abstraction implemented by Windows, macOS, Linux, and Mock display backends.
pub trait DisplayBackend: Send {
    fn kind(&self) -> BackendKind;

    fn capabilities(&self) -> BackendCapabilities;

    fn diagnose(&self) -> BackendDiagnostic;

    fn list_monitors(&self) -> Result<Vec<VirtualMonitorInfo>>;

    fn create_monitor(&mut self, config: VirtualMonitorConfig) -> Result<VirtualMonitorInfo>;

    fn update_monitor(
        &mut self,
        id: &MonitorId,
        config: VirtualMonitorConfig,
    ) -> Result<VirtualMonitorInfo>;

    fn remove_monitor(&mut self, id: &MonitorId) -> Result<()>;

    fn remove_all(&mut self) -> Result<usize> {
        let monitors = self.list_monitors()?;
        let mut removed = 0;
        for m in monitors {
            self.remove_monitor(&m.id)?;
            removed += 1;
        }
        Ok(removed)
    }
}
