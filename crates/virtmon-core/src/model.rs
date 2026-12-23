use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

/// Unique identifier for a virtual monitor managed by VirtMon.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub Uuid);

impl MonitorId {
    pub fn new() -> Self {
        Self(Uuid::new_v4())
    }

    /// Short 8-character prefix for CLI tables and tray menus.
    pub fn short(&self) -> String {
        let s = self.0.to_string();
        s.chars().take(8).collect()
    }
}

impl Default for MonitorId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for MonitorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Supported display backend kinds across OSes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackendKind {
    /// Auto-select the best native backend available, falling back to `Mock` only if requested.
    Auto,
    /// macOS private CoreGraphics `CGVirtualDisplay` API (same mechanism as BetterDummy / BetterDisplay).
    MacOsCgVirtualDisplay,
    /// Windows Indirect Display Driver (`IddCx` / `VirtualDrivers/Virtual-Display-Driver` `MttVDD`).
    WindowsIddCx,
    /// Linux upstream Virtual Kernel Mode Setting (`vkms` kernel module).
    LinuxVkms,
    /// Linux Extensible Virtual Display Interface (`evdi` DKMS kernel module).
    LinuxEvdi,
    /// Linux Wayland compositor native headless outputs (Sway, Hyprland, KWin, Mutter).
    LinuxWaylandHeadless,
    /// Linux X11 dummy / disconnected output via `xrandr` / `xf86-video-dummy`.
    LinuxX11Dummy,
    /// Synthetic in-memory/persisted backend for development, CI, and driver-free testing.
    Mock,
}

impl BackendKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            BackendKind::Auto => "auto",
            BackendKind::MacOsCgVirtualDisplay => "macos-cgvirtualdisplay",
            BackendKind::WindowsIddCx => "windows-iddcx",
            BackendKind::LinuxVkms => "linux-vkms",
            BackendKind::LinuxEvdi => "linux-evdi",
            BackendKind::LinuxWaylandHeadless => "linux-wayland-headless",
            BackendKind::LinuxX11Dummy => "linux-x11-dummy",
            BackendKind::Mock => "mock",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            BackendKind::Auto => "Auto Detect",
            BackendKind::MacOsCgVirtualDisplay => "macOS CGVirtualDisplay",
            BackendKind::WindowsIddCx => "Windows IddCx (VirtMonIddCx / MttVDD)",
            BackendKind::LinuxVkms => "Linux VKMS",
            BackendKind::LinuxEvdi => "Linux EVDI",
            BackendKind::LinuxWaylandHeadless => "Linux Wayland Headless",
            BackendKind::LinuxX11Dummy => "Linux X11 Dummy",
            BackendKind::Mock => "Mock (Synthetic)",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "macos" | "cgvirtualdisplay" | "macos-cgvirtualdisplay" | "betterdummy" => {
                Some(Self::MacOsCgVirtualDisplay)
            }
            "windows" | "iddcx" | "mttvdd" | "vdd" | "windows-iddcx" => Some(Self::WindowsIddCx),
            "vkms" | "linux-vkms" => Some(Self::LinuxVkms),
            "evdi" | "linux-evdi" => Some(Self::LinuxEvdi),
            "wayland" | "linux-wayland" | "linux-wayland-headless" => {
                Some(Self::LinuxWaylandHeadless)
            }
            "x11" | "xrandr" | "dummy" | "linux-x11-dummy" => Some(Self::LinuxX11Dummy),
            "mock" | "synthetic" | "test" => Some(Self::Mock),
            _ => None,
        }
    }

    pub fn all_concrete() -> &'static [BackendKind] {
        &[
            BackendKind::MacOsCgVirtualDisplay,
            BackendKind::WindowsIddCx,
            BackendKind::LinuxVkms,
            BackendKind::LinuxEvdi,
            BackendKind::LinuxWaylandHeadless,
            BackendKind::LinuxX11Dummy,
            BackendKind::Mock,
        ]
    }
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// A single display mode (pixel dimensions + refresh rate + optional HiDPI flag).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh_rate_hz: f64,
    #[serde(default)]
    pub hidpi: bool,
}

impl DisplayMode {
    pub fn new(width: u32, height: u32, refresh_rate_hz: f64, hidpi: bool) -> Self {
        Self {
            width,
            height,
            refresh_rate_hz,
            hidpi,
        }
    }

    /// Logical resolution width in points when HiDPI 2x scaling is active.
    pub fn logical_width(&self) -> u32 {
        if self.hidpi {
            (self.width / 2).max(1)
        } else {
            self.width
        }
    }

    /// Logical resolution height in points when HiDPI 2x scaling is active.
    pub fn logical_height(&self) -> u32 {
        if self.hidpi {
            (self.height / 2).max(1)
        } else {
            self.height
        }
    }
}

impl fmt::Display for DisplayMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.hidpi {
            write!(
                f,
                "{}x{} @ {:.0}Hz (HiDPI, logical {}x{})",
                self.width,
                self.height,
                self.refresh_rate_hz,
                self.logical_width(),
                self.logical_height()
            )
        } else {
            write!(f, "{}x{} @ {:.0}Hz", self.width, self.height, self.refresh_rate_hz)
        }
    }
}

/// Virtual desktop coordinates for positioning the display relative to primary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// Physical panel size in millimeters (used by macOS CGVirtualDisplay for accurate PPI/scaling).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicalSizeMm {
    pub width_mm: f64,
    pub height_mm: f64,
}

impl PhysicalSizeMm {
    /// Compute physical dimensions from pixel aspect ratio and a diagonal size in inches.
    pub fn from_diagonal_inches(width_px: u32, height_px: u32, diagonal_inches: f64) -> Self {
        let w = width_px.max(1) as f64;
        let h = height_px.max(1) as f64;
        let diag_px = (w * w + h * h).sqrt();
        let mm_per_px = (diagonal_inches * 25.4) / diag_px;
        Self {
            width_mm: (w * mm_per_px).round(),
            height_mm: (h * mm_per_px).round(),
        }
    }
}

/// Complete specification used to create or update a virtual monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualMonitorConfig {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate_hz: f64,
    /// Display scale factor (e.g. 1.0 = standard, 2.0 = Retina/HiDPI 200%, 1.5 = 150%).
    pub scale: f64,
    /// Enables Retina/HiDPI mode generation (matches `CGVirtualDisplaySettings.hiDPI = YES`).
    pub hidpi: bool,
    pub position: Position,
    /// Estimated diagonal panel size in inches used to derive `size_mm`.
    pub diagonal_inches: f64,
    /// Optional explicit preset ID this monitor was created from (for display/UI tracking).
    pub preset_id: Option<String>,
    /// Additional resolution modes exposed to the OS (mirrors BetterDummy's resolution list).
    #[serde(default)]
    pub modes: Vec<DisplayMode>,
    /// Synthetic hardware identifiers (matches `CGVirtualDisplayDescriptor` fields).
    #[serde(default = "default_vendor_id")]
    pub vendor_id: u32,
    #[serde(default = "default_product_id")]
    pub product_id: u32,
    #[serde(default = "default_serial_number")]
    pub serial_number: u32,
}

fn default_vendor_id() -> u32 {
    0x564D // "VM"
}

fn default_product_id() -> u32 {
    0x0100
}

fn default_serial_number() -> u32 {
    0x0001
}

impl Default for VirtualMonitorConfig {
    fn default() -> Self {
        Self {
            name: "VirtMon Display".to_string(),
            width: 1920,
            height: 1080,
            refresh_rate_hz: 60.0,
            scale: 2.0,
            hidpi: true,
            position: Position::default(),
            diagonal_inches: 27.0,
            preset_id: Some("16-9-1080p".to_string()),
            modes: Vec::new(),
            vendor_id: default_vendor_id(),
            product_id: default_product_id(),
            serial_number: default_serial_number(),
        }
    }
}

impl VirtualMonitorConfig {
    /// Physical panel size in millimeters derived from resolution and diagonal inches.
    pub fn physical_size_mm(&self) -> PhysicalSizeMm {
        PhysicalSizeMm::from_diagonal_inches(self.width, self.height, self.diagonal_inches)
    }

    /// Maximum pixel dimensions across the active mode and all extra modes.
    pub fn max_dimensions(&self) -> (u32, u32) {
        let mut max_w = self.width;
        let mut max_h = self.height;
        for m in &self.modes {
            max_w = max_w.max(m.width);
            max_h = max_h.max(m.height);
        }
        (max_w, max_h)
    }

    /// Returns a human-readable aspect ratio string (e.g. "16:9").
    pub fn aspect_ratio_label(&self) -> String {
        let g = gcd(self.width.max(1), self.height.max(1));
        format!("{}:{}", self.width / g, self.height / g)
    }

    /// Validates configuration invariants before applying to a backend.
    pub fn validate(&self) -> crate::Result<()> {
        if self.name.trim().is_empty() {
            return Err(crate::VirtMonError::InvalidConfig(
                "monitor name cannot be empty".to_string(),
            ));
        }
        if self.width < 320 || self.height < 200 {
            return Err(crate::VirtMonError::InvalidConfig(format!(
                "resolution {}x{} is below minimum 320x200",
                self.width, self.height
            )));
        }
        if self.width > 15360 || self.height > 8640 {
            return Err(crate::VirtMonError::InvalidConfig(format!(
                "resolution {}x{} exceeds maximum supported 15360x8640",
                self.width, self.height
            )));
        }
        if !self.refresh_rate_hz.is_finite()
            || self.refresh_rate_hz < 1.0
            || self.refresh_rate_hz > 500.0
        {
            return Err(crate::VirtMonError::InvalidConfig(format!(
                "refresh rate {:.1}Hz must be between 1 and 500 Hz",
                self.refresh_rate_hz
            )));
        }
        if !self.scale.is_finite() || self.scale < 0.5 || self.scale > 4.0 {
            return Err(crate::VirtMonError::InvalidConfig(format!(
                "scale factor {:.2} must be between 0.5 and 4.0",
                self.scale
            )));
        }
        if !self.diagonal_inches.is_finite()
            || self.diagonal_inches < 4.0
            || self.diagonal_inches > 120.0
        {
            return Err(crate::VirtMonError::InvalidConfig(format!(
                "diagonal size {:.1}\" must be between 4\" and 120\"",
                self.diagonal_inches
            )));
        }
        Ok(())
    }
}

/// Lifecycle state of a virtual monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MonitorStatus {
    /// Actively registered with the OS display server (or mock backend).
    Active,
    /// Configuration written, awaiting OS/driver reload or reconnect.
    PendingReload,
    /// Disconnected / paused.
    Disconnected,
}

impl fmt::Display for MonitorStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MonitorStatus::Active => write!(f, "active"),
            MonitorStatus::PendingReload => write!(f, "pending-reload"),
            MonitorStatus::Disconnected => write!(f, "disconnected"),
        }
    }
}

/// Runtime view of a managed virtual monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VirtualMonitorInfo {
    pub id: MonitorId,
    pub backend: BackendKind,
    pub status: MonitorStatus,
    /// OS-assigned display identifier when available (e.g. `CGDirectDisplayID` on macOS, connector name on Linux).
    pub os_display_id: Option<String>,
    pub config: VirtualMonitorConfig,
    /// Optional human-readable backend note (e.g. reload instruction or mirroring tip).
    pub note: Option<String>,
}

/// Returns the next monotonic numeric suffix for OS display IDs sharing `prefix`.
pub fn next_numeric_suffix(monitors: &[VirtualMonitorInfo], prefix: &str) -> u32 {
    monitors
        .iter()
        .filter_map(|m| m.os_display_id.as_deref())
        .filter_map(|id| id.strip_prefix(prefix))
        .filter_map(|n| n.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// Ensures `config.serial_number` is non-zero and does not collide with any existing monitor.
pub fn assign_unique_serial(config: &mut VirtualMonitorConfig, existing: &[VirtualMonitorInfo]) {
    if config.serial_number != 0
        && !existing
            .iter()
            .any(|m| m.config.serial_number == config.serial_number)
    {
        return;
    }
    config.serial_number = existing
        .iter()
        .map(|m| m.config.serial_number)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
}

fn gcd(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = b;
        b = a % b;
        a = t;
    }
    a.max(1)
}
