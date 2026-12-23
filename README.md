# VirtMon — Cross-Platform Virtual Monitor Manager (Rust)

**VirtMon** is a Rust workspace for creating, configuring, and removing virtual monitors across **macOS**, **Windows**, and **Linux** — shipping with:

- **`virtmon-core`** — Domain model, BetterDummy-style aspect-ratio & HiDPI resolution preset catalog, JSON state store, `DisplayBackend` trait, and a synthetic **Mock** backend for CI/driver-free testing.
- **`virtmon-platform`** — OS-specific backends:
  - **macOS (`macos-cgvirtualdisplay`)** — Private CoreGraphics `CGVirtualDisplay` Objective-C runtime bridge (same mechanism used by **BetterDummy / BetterDisplay**).
  - **Windows (`windows-iddcx`)** — Bundles this repo's own MIT-licensed **`VirtMonIddCx`** driver (`drivers/windows/VirtMonIddCx/`), embedded right inside the executable and auto-installed on first run.
  - **Linux** — Supports **Wayland Headless** (`Sway`, `Hyprland`, `KDE KWin`, `GNOME Mutter`), **VKMS** (upstream kernel module), **EVDI** (DKMS framebuffer module), and **X11 Dummy** (`xf86-video-dummy` / `xrandr`).
- **`drivers/windows/VirtMonIddCx/`** — Built-in MIT-licensed Windows UMDF 2 / `IddCx` virtual display driver (~62 KB compiled; eligible for **free SignPath Foundation OSS signing** on GitHub).
- **`virtmon` (`virtmon-cli`)** — Full-featured CLI with JSON output, presets browser, diagnostics (`doctor`), and OS driver guides.
- **`virtmon-gui`** — Cross-platform desktop GUI (`eframe`/`egui`) with a built-in **system tray icon** (`tray-icon`) on Windows, macOS, and Linux.

---

## Platform Deep-Dive (Answers to Key Questions)

### 1. How BetterDummy creates virtual monitors on macOS (and can we match its resolution list?)
- **No driver installation required on macOS.**
- BetterDummy / BetterDisplay uses macOS's private CoreGraphics Objective-C classes:
  - `CGVirtualDisplayDescriptor` (`name`, `maxPixelsWide`, `maxPixelsHigh`, `sizeInMillimeters`, `vendorID`, `productID`, `serialNum`, `queue`)
  - `CGVirtualDisplayMode` (`initWithWidth:height:refreshRate:`)
  - `CGVirtualDisplaySettings` (`modes` array + `hiDPI = 1`)
  - `CGVirtualDisplay` (`initWithDescriptor:`, `applySettings:`, `displayID`)
- **Resolution list parity: YES.** VirtMon populates the full aspect-ratio mode ladder (`16:9`, `16:10`, `21:9`, `32:9`, `3:2`, `4:3`, `5:4`, `1:1`, `9:16`, `9:19.5`) up to 5K/6K/8K with `hiDPI = 1` enabled.
- *Caveats:* Private APIs cannot be distributed on the Mac App Store; refresh rate may be capped at 60 Hz depending on macOS version; the host app (`virtmon-gui`) must stay running while the virtual display is connected.

### 2. Does Windows require installing a driver?
- **Yes.** Windows has no user-space virtual monitor API; it requires an **Indirect Display Driver (`IddCx`)**.
- VirtMon embeds its own MIT-licensed **`VirtMonIddCx`** driver (~62 KB) directly inside the executable.
- **Automatic install:** Launch `virtmon-gui.exe` (prompts UAC once on first run) or run:
  ```powershell
  virtmon.exe install-driver
  ```
- VirtMon extracts the driver to `C:\ProgramData\VirtMon\driver\`, registers `Root\VirtMonIddCx`, and writes your monitor count and BetterDummy-style resolution list to `C:\ProgramData\VirtMon\iddcx_config.json` (override path with `VIRTMON_IDDCX_CONFIG`).
- See [drivers/windows/README.md](drivers/windows/README.md) for local WDK build, test-signing, and free SignPath Foundation OSS signing details.

### 3. Linux possibilities & recommendations

| Backend | Layer | GPU Accelerated? | Driver Needed? | Best For |
| :--- | :--- | :--- | :--- | :--- |
| **Wayland Headless** | Compositor (Sway/Hyprland/KDE/GNOME) | Yes | No | Modern desktops, streaming, lowest overhead |
| **VKMS** | Upstream kernel module (`vkms`) | No (CPU) | Built-in (`modprobe vkms`) | Wayland & X11, CI/headless servers, no DKMS breakage |
| **EVDI** | Out-of-tree DKMS (`evdi-dkms`) | No (CPU) | Yes (`evdi-dkms`) | Raw framebuffer capture / custom streaming via `libevdi` |
| **X11 Dummy** | Xorg (`xf86-video-dummy`) | No (CPU) | Yes | Legacy X11-only environments |

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for detailed architecture diagrams and notes.

---

## Building & Running

### Prerequisites
- **Rust toolchain** (via [rustup](https://rustup.rs/) or `winget install Rustlang.Rustup`).
- **Windows:** Visual Studio Build Tools with C++ workload (required by `rustc` MSVC target).
- **macOS:** Xcode Command Line Tools (`xcode-select --install`).
- **Linux (for `virtmon-gui` tray icon):**
  ```bash
  # Debian / Ubuntu
  sudo apt install libgtk-3-dev libayatana-appindicator3-dev \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
  ```

### Commands

```bash
# Build all crates (CLI + GUI + core + platform)
cargo build --workspace

# Run unit tests
cargo test --workspace

# Launch the GUI + system tray app
cargo run -p virtmon-gui

# CLI examples
cargo run -p virtmon-cli -- doctor
cargo run -p virtmon-cli -- driver-guide windows
cargo run -p virtmon-cli -- presets --modes
cargo run -p virtmon-cli -- --backend mock create --preset 16-9-1440p --name "Studio Dummy"
cargo run -p virtmon-cli -- --backend mock list
cargo run -p virtmon-cli -- --backend mock clear
```

---

## Workspace Layout

```text
├── Cargo.toml
├── crates/
│   ├── virtmon-core/        # Models, BetterDummy presets, DisplayBackend trait, MockBackend, store
│   ├── virtmon-platform/    # macOS CGVirtualDisplay, Windows VirtMonIddCx, Linux VKMS/EVDI/Wayland/X11
│   ├── virtmon-cli/         # `virtmon` command-line binary
│   └── virtmon-gui/         # `virtmon-gui` desktop app (eframe/egui) + system tray (tray-icon)
├── drivers/
│   └── windows/README.md    # Windows IddCx driver requirements & signing guide
└── docs/
    └── ARCHITECTURE.md      # Technical architecture & BetterDummy/Windows/Linux breakdown
```
