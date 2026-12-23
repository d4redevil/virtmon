pub mod backend;
pub mod error;
pub mod manager;
pub mod mock;
pub mod model;
pub mod presets;
pub mod store;

pub use backend::{BackendCapabilities, BackendDiagnostic, DisplayBackend};
pub use error::{Result, VirtMonError};
pub use manager::MonitorManager;
pub use mock::MockBackend;
pub use model::{
    assign_unique_serial, next_numeric_suffix, BackendKind, DisplayMode, MonitorId, MonitorStatus,
    PhysicalSizeMm, Position, VirtualMonitorConfig, VirtualMonitorInfo,
};
pub use presets::{builtin_presets, find_preset, presets_for_aspect, AspectRatio, ResolutionPreset};
