# VirtMon Architecture

## High-Level Design

```mermaid
flowchart TD
    GUI["virtmon-gui (eframe/egui + tray-icon)"] --> CORE["virtmon-core (MonitorManager, Presets, Models)"]
    CLI["virtmon-cli (clap)"] --> CORE
    CORE --> PLAT["virtmon-platform (DisplayBackend adapters)"]
    PLAT --> MAC["macOS: CGVirtualDisplay (Obj-C runtime)"]
    PLAT --> WIN["Windows: VirtMonIddCx (UMDF 2 / IddCx)"]
    PLAT --> LNX["Linux: Wayland Headless / VKMS / EVDI / X11 Dummy"]
    PLAT --> MOCK["MockBackend (JSON-persisted synthetic backend)"]
```

## Crate Responsibilities

1. **`virtmon-core`**
   - Pure Rust domain types (`VirtualMonitorConfig`, `VirtualMonitorInfo`, `DisplayMode`, `Position`, `PhysicalSizeMm`, `BackendKind`).
   - `presets.rs`: BetterDummy-inspired preset catalog across 10 aspect ratios (`16:9`, `16:10`, `21:9`, `32:9`, `3:2`, `4:3`, `5:4`, `1:1`, `9:16`, `9:19.5`). Each preset generates a full resolution ladder matching the aspect ratio with optional HiDPI (`2×` backing) flags.
   - `backend.rs`: Uniform `DisplayBackend` trait plus `BackendCapabilities` and `BackendDiagnostic`.
   - `mock.rs`: Synthetic backend for testing CLI, GUI, tray icon, and CI pipelines without any kernel or indirect display driver installed.
   - `store.rs`: OS-standard JSON configuration persistence via `directories`.

2. **`virtmon-platform`**
   - **macOS (`macos.rs`)**: Calls `libobjc` directly (`objc_getClass`, `sel_registerName`, `objc_msgSend`) to construct `CGVirtualDisplayDescriptor`, `CGVirtualDisplayMode[]`, `CGVirtualDisplaySettings` (`hiDPI`), and `CGVirtualDisplay` without needing private Apple SDK headers at compile time. Retains each display handle in memory until removed or process exit.
   - **Windows (`windows.rs` + `windows_installer.rs` + `build.rs`)**: Embeds the compiled `VirtMonIddCx` driver (~62 KB) directly into the binary when present, auto-installs `Root\VirtMonIddCx` on first run via native Win32 SetupAPI/NewDev (one UAC prompt), writes deduplicated monitor counts and mode lists to `C:\ProgramData\VirtMon\iddcx_config.json`, and restarts the virtual adapter via `pnputil`.
   - **Linux (`linux.rs`)**: Provides four concrete backends covering modern Wayland compositors (`swaymsg create_output`, `hyprctl output create headless`, KWin/Mutter guidance), upstream `vkms`, out-of-tree `evdi`, and legacy Xorg `xf86-video-dummy` (`20-virtmon-dummy.conf` + `xrandr` command generation).

3. **`virtmon-cli`**
   - Thin CLI wrapper around `MonitorManager` and `virtmon-platform` with `--backend`, `--json`, `create`, `list`, `update`, `remove`, `clear`, `presets`, `backends`, `doctor`, `driver-guide`, and `install-driver`.

4. **`virtmon-gui`**
   - Cross-platform GUI built with `eframe`/`egui` and OS system tray integration via `tray-icon` (using a procedurally generated 32×32 RGBA icon in `icon.rs`).
   - Tray icon is initialized inside `eframe`'s `CreationContext` callback so macOS, Windows, and Linux event loops stay consistent.
   - Dynamic tray menu updates automatically whenever monitors are created, edited, or removed, with quick-create BetterDummy presets right from the tray.

## Roadmap Ideas

- **Windows live hot-plug**: Add an IPC/event channel inside `VirtMonIddCx` so monitors arrive/depart without restarting the adapter.
- **macOS display mirroring**: Integrate `CGConfigureDisplayMirrorOfDisplay` so users can mirror a high-res HiDPI dummy onto a physical monitor with one click (matching BetterDummy's flagship feature).
- **Linux KDE KWin / GNOME Mutter D-Bus**: Drive KWin/Mutter virtual monitor APIs natively via `zbus`.
- **Daemon mode**: Add a lightweight background IPC service (`virtmon-daemon`) so CLI commands can keep macOS `CGVirtualDisplay` objects alive across CLI invocations.
