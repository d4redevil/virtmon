pub mod linux;
pub mod macos;
pub mod windows;
pub mod windows_installer;

pub use linux::LinuxBackend;
pub use macos::MacOsVirtualDisplayBackend;
pub use windows::WindowsIddCxBackend;

use virtmon_core::{BackendDiagnostic, BackendKind, DisplayBackend, MockBackend, Result};

/// Instantiates the requested display backend.
///
/// When `BackendKind::Auto` is passed, VirtMon picks the best native backend for the
/// current OS if it reports itself ready, otherwise falls back cleanly to `MockBackend`
/// so the CLI/GUI remains immediately usable for prototyping and configuration.
pub fn create_backend(kind: BackendKind) -> Result<Box<dyn DisplayBackend>> {
    match kind {
        BackendKind::Auto => {
            let best = detect_default_backend();
            create_backend(best)
        }
        BackendKind::MacOsCgVirtualDisplay => Ok(Box::new(MacOsVirtualDisplayBackend::new())),
        BackendKind::WindowsIddCx => Ok(Box::new(WindowsIddCxBackend::new()?)),
        BackendKind::LinuxVkms => Ok(Box::new(LinuxBackend::vkms()?)),
        BackendKind::LinuxEvdi => Ok(Box::new(LinuxBackend::evdi()?)),
        BackendKind::LinuxWaylandHeadless => Ok(Box::new(LinuxBackend::wayland_headless()?)),
        BackendKind::LinuxX11Dummy => Ok(Box::new(LinuxBackend::x11_dummy()?)),
        BackendKind::Mock => Ok(Box::new(MockBackend::persistent()?)),
    }
}

/// Detects the most capable ready backend on the current operating system.
pub fn detect_default_backend() -> BackendKind {
    #[cfg(target_os = "macos")]
    {
        let mac = MacOsVirtualDisplayBackend::new();
        if mac.diagnose().available {
            return BackendKind::MacOsCgVirtualDisplay;
        }
    }

    #[cfg(target_os = "windows")]
    {
        if let Ok(win) = WindowsIddCxBackend::new() {
            if win.diagnose().available {
                return BackendKind::WindowsIddCx;
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        for candidate in [
            BackendKind::LinuxWaylandHeadless,
            BackendKind::LinuxVkms,
            BackendKind::LinuxEvdi,
            BackendKind::LinuxX11Dummy,
        ] {
            if let Ok(b) = LinuxBackend::new(candidate) {
                if b.diagnose().available {
                    return candidate;
                }
            }
        }
    }

    BackendKind::Mock
}

/// Runs diagnostics across every backend so users can inspect drivers and requirements.
pub fn diagnose_all() -> Vec<BackendDiagnostic> {
    let mut results = Vec::new();
    for &kind in BackendKind::all_concrete() {
        match create_backend(kind) {
            Ok(backend) => results.push(backend.diagnose()),
            Err(err) => results.push(BackendDiagnostic {
                backend: kind,
                available: false,
                summary: format!("Error initializing backend: {err}"),
                details: Vec::new(),
                install_hint: None,
            }),
        }
    }
    results
}

/// Concise platform setup guide exposed through `virtmon driver-guide`.
pub fn driver_guide(platform: Option<&str>) -> String {
    let target = platform
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| std::env::consts::OS.to_string());

    match target.as_str() {
        "macos" | "darwin" | "mac" => "\
=== macOS Virtual Monitor Setup (BetterDummy Method) ===
Driver install required: NO

How BetterDummy / VirtMon works on macOS:
  Uses CoreGraphics private Objective-C classes:
    - CGVirtualDisplayDescriptor (name, maxPixelsWide/High, sizeInMillimeters, vendor/product/serial, queue)
    - CGVirtualDisplayMode (initWithWidth:height:refreshRate: for every resolution in the preset list)
    - CGVirtualDisplaySettings (modes array + hiDPI = 1 for crisp Retina scaling)
    - CGVirtualDisplay (initWithDescriptor:, applySettings:, displayID)

Resolutions list:
  YES — VirtMon populates the full aspect-ratio mode list (16:9, 16:10, 21:9, 32:9, 3:2, 4:3,
  portrait, up to 5K/6K/8K) with HiDPI enabled, matching BetterDummy's workflow.

Notes:
  - Keep `virtmon-gui` (tray app) running while you need the virtual display connected.
  - Private APIs are not eligible for the Mac App Store.
  - Refresh rate may be clamped to 60 Hz depending on macOS version.
"
        .to_string(),
        "windows" | "win" => "\
=== Windows Virtual Monitor Setup (IddCx / MttVDD) ===
Driver install required: YES (Windows requires an Indirect Display Driver / IddCx)

Recommended (no Test Signing Mode required):
  winget install --id=VirtualDrivers.Virtual-Display-Driver -e

Why:
  - Commercially code-signed releases work on Windows 10/11 (x64 & ARM64) with Secure Boot on.
  - Supports custom resolution lists, refresh rates (60/90/120/144/240 Hz), HDR, and HiDPI.
  - VirtMon automatically writes `C:\\VirtualDisplayDriver\\vdd_settings.xml` (override path with VIRTMON_VDD_SETTINGS).

Self-compiled custom IddCx driver alternative:
  - Requires Visual Studio 2022 + Windows Driver Kit (WDK).
  - Unsigned local builds require `bcdedit /set testsigning on` + reboot.
  - Production distribution requires WHQL / EV attestation signing.

Testing without installing a driver:
  Use `--backend mock` in CLI or select `Mock (Synthetic)` in the GUI.
"
        .to_string(),
        "linux" => "\
=== Linux Virtual Monitor Options ===
1. Wayland Headless (RECOMMENDED on modern desktops):
   - GPU-accelerated, no kernel module required.
   - Sway:     swaymsg create_output
   - Hyprland: hyprctl output create headless <name>
   - KDE KWin: kscreen-doctor virtual output support
   - GNOME:    Mutter headless / PipeWire virtual monitor API

2. VKMS (Virtual Kernel Mode Setting — RECOMMENDED kernel-level option):
   - Upstream inside the Linux kernel (no DKMS breakages across kernel updates).
   - Works on both Wayland and X11; CPU-rendered software display.
   - Enable: sudo modprobe vkms

3. EVDI (Extensible Virtual Display Interface):
   - Out-of-tree DKMS module (`evdi-dkms`) originally built for DisplayLink.
   - Best if you need raw framebuffer capture/streaming via libevdi.
   - Enable: sudo apt install evdi-dkms && sudo modprobe evdi initial_device_count=2

4. X11 Dummy Driver (`xf86-video-dummy`):
   - Legacy Xorg-only software framebuffer (does NOT work on Wayland).
   - VirtMon can generate `20-virtmon-dummy.conf` and `xrandr` mode commands automatically.
"
        .to_string(),
        _ => format!(
            "Unknown platform '{target}'. Valid choices: windows, macos, linux."
        ),
    }
}
