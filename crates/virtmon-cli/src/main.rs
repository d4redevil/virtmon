use anyhow::{anyhow, bail, Context, Result};
use clap::{Parser, Subcommand};
use virtmon_core::{
    builtin_presets, find_preset, BackendKind, MonitorManager, Position, VirtualMonitorConfig,
};
use virtmon_platform::{create_backend, diagnose_all, driver_guide};

#[derive(Parser, Debug)]
#[command(
    name = "virtmon",
    version,
    about = "Cross-platform virtual monitor manager (Windows, macOS, Linux)",
    long_about = "Create, list, configure, and remove virtual monitors across macOS (CGVirtualDisplay), \
                  Windows (IddCx / MttVDD), Linux (VKMS / EVDI / Wayland / X11), and Mock backends."
)]
struct Cli {
    /// Backend to use: auto, mock, macos, windows, vkms, evdi, wayland, x11
    #[arg(long, global = true, default_value = "auto")]
    backend: String,

    /// Print machine-readable JSON output
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Create a new virtual monitor from a BetterDummy-style preset or custom dimensions
    Create {
        /// Preset ID (see `virtmon presets`), e.g. 16-9-1440p, 21-9-uwqhd, 16-10-1600p
        #[arg(long, short)]
        preset: Option<String>,

        /// Human-readable display name
        #[arg(long, short)]
        name: Option<String>,

        /// Custom width in pixels (required if --preset is omitted)
        #[arg(long)]
        width: Option<u32>,

        /// Custom height in pixels (required if --preset is omitted)
        #[arg(long)]
        height: Option<u32>,

        /// Refresh rate in Hz
        #[arg(long, default_value_t = 60.0)]
        refresh: f64,

        /// Enable HiDPI / Retina mode generation
        #[arg(long)]
        hidpi: bool,

        /// Disable HiDPI / Retina mode generation
        #[arg(long, conflicts_with = "hidpi")]
        no_hidpi: bool,

        /// Scale factor (e.g. 1.0, 1.5, 2.0)
        #[arg(long)]
        scale: Option<f64>,

        /// Horizontal desktop position (pixels)
        #[arg(long, default_value_t = 0)]
        x: i32,

        /// Vertical desktop position (pixels)
        #[arg(long, default_value_t = 0)]
        y: i32,

        /// Diagonal panel size in inches (used to compute physical mm dimensions)
        #[arg(long)]
        diagonal: Option<f64>,

        /// Keep the CLI process running until Ctrl+C (required on macOS to keep CGVirtualDisplay attached)
        #[arg(long)]
        hold: bool,
    },

    /// List managed virtual monitors
    List,

    /// Update an existing virtual monitor (by ID prefix, OS display ID, or name)
    Update {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        width: Option<u32>,
        #[arg(long)]
        height: Option<u32>,
        #[arg(long)]
        refresh: Option<f64>,
        #[arg(long)]
        scale: Option<f64>,
        #[arg(long)]
        hidpi: Option<bool>,
        #[arg(long)]
        x: Option<i32>,
        #[arg(long)]
        y: Option<i32>,
    },

    /// Remove a virtual monitor by ID prefix, OS display ID, or name
    Remove { id: String },

    /// Remove all managed virtual monitors on the selected backend
    Clear,

    /// List BetterDummy-inspired resolution presets and aspect ratios
    Presets {
        /// Optional aspect ratio filter (e.g. 16:9, 16:10, 21:9, 32:9, 9:16)
        #[arg(long)]
        aspect: Option<String>,

        /// Print the complete resolution mode ladder for each preset
        #[arg(long)]
        modes: bool,
    },

    /// Show available display backends and their capability matrix
    Backends,

    /// Diagnose platform drivers, permissions, and backend readiness
    Doctor,

    /// Show OS-specific driver setup instructions (windows, macos, linux)
    DriverGuide {
        /// Target OS: windows, macos, or linux (defaults to current OS)
        platform: Option<String>,
    },

    /// Extract and install the embedded VirtMonIddCx driver on Windows (requests Admin/UAC)
    InstallDriver {
        /// Internal flag used when re-launched elevated via UAC
        #[arg(long, hide = true)]
        elevated: bool,
    },
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    let cli = Cli::parse();
    let backend_kind = BackendKind::parse(&cli.backend)
        .ok_or_else(|| anyhow!("unknown backend '{}'. Try: auto, mock, macos, windows, vkms, evdi, wayland, x11", cli.backend))?;

    match cli.command {
        Commands::Presets { aspect, modes } => cmd_presets(aspect.as_deref(), modes, cli.json),
        Commands::Doctor => cmd_doctor(cli.json),
        Commands::DriverGuide { platform } => {
            println!("{}", driver_guide(platform.as_deref()));
            Ok(())
        }
        Commands::InstallDriver { elevated } => {
            let msg = if elevated {
                virtmon_platform::windows_installer::perform_elevated_install()?
            } else {
                virtmon_platform::windows_installer::launch_elevated_install(
                    "install-driver --elevated",
                )?
            };
            println!("{msg}");
            Ok(())
        }
        Commands::Backends => cmd_backends(cli.json),
        command => {
            let backend = create_backend(backend_kind)
                .with_context(|| format!("initializing backend '{backend_kind}'"))?;
            let mut manager = MonitorManager::new(backend);
            match command {
                Commands::Create {
                    preset,
                    name,
                    width,
                    height,
                    refresh,
                    hidpi,
                    no_hidpi,
                    scale,
                    x,
                    y,
                    diagonal,
                    hold,
                } => {
                    let hidpi_override = if hidpi {
                        Some(true)
                    } else if no_hidpi {
                        Some(false)
                    } else {
                        None
                    };

                    let mut cfg = if let Some(preset_id) = preset {
                        let p = find_preset(&preset_id)
                            .ok_or_else(|| anyhow!("preset '{preset_id}' not found; run `virtmon presets`"))?;
                        let mut c = p.to_config(name, Some(refresh));
                        if let Some(h) = hidpi_override {
                            c.hidpi = h;
                            c.scale = if h { 2.0 } else { 1.0 };
                            c.modes = p.generate_modes(refresh, h);
                        }
                        c
                    } else {
                        let (Some(w), Some(h)) = (width, height) else {
                            bail!("provide either --preset <id> or both --width <px> and --height <px>");
                        };
                        let use_hidpi = hidpi_override.unwrap_or(true);
                        VirtualMonitorConfig {
                            name: name.unwrap_or_else(|| format!("VirtMon {w}x{h}")),
                            width: w,
                            height: h,
                            refresh_rate_hz: refresh,
                            hidpi: use_hidpi,
                            scale: if use_hidpi { 2.0 } else { 1.0 },
                            preset_id: None,
                            ..VirtualMonitorConfig::default()
                        }
                    };

                    if let Some(s) = scale {
                        cfg.scale = s;
                    }
                    if let Some(d) = diagonal {
                        cfg.diagonal_inches = d;
                    }
                    cfg.position = Position { x, y };

                    let info = manager.create(cfg)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&info)?);
                    } else {
                        println!(
                            "Created monitor {} ({})",
                            info.id.short(),
                            info.backend.display_name()
                        );
                        println!("  Name:       {}", info.config.name);
                        println!(
                            "  Resolution: {}x{} @ {:.0}Hz ({})",
                            info.config.width,
                            info.config.height,
                            info.config.refresh_rate_hz,
                            if info.config.hidpi { "HiDPI" } else { "1x" }
                        );
                        println!("  Modes:      {} exposed", info.config.modes.len().max(1));
                        println!("  Serial:     #{}", info.config.serial_number);
                        println!("  OS ID:      {}", info.os_display_id.as_deref().unwrap_or("-"));
                        println!("  Status:     {}", info.status);
                        if let Some(note) = info.note {
                            println!("  Note:       {note}");
                        }
                        if info.backend == BackendKind::MacOsCgVirtualDisplay && !hold {
                            println!("  Warning:    macOS disconnects CGVirtualDisplay as soon as this CLI exits. Re-run with --hold or use virtmon-gui.");
                        }
                    }
                    if hold {
                        eprintln!("Holding virtual monitor active. Press Ctrl+C to disconnect and exit...");
                        loop {
                            std::thread::sleep(std::time::Duration::from_secs(3600));
                        }
                    }
                    Ok(())
                }
                Commands::List => {
                    let monitors = manager.list()?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&monitors)?);
                        return Ok(());
                    }
                    if monitors.is_empty() {
                        println!(
                            "No virtual monitors active on backend '{}'.",
                            manager.backend_kind().display_name()
                        );
                        return Ok(());
                    }
                    println!(
                        "{:<10} {:<26} {:<16} {:<8} {:<14} {}",
                        "ID", "NAME", "RESOLUTION", "HiDPI", "STATUS", "OS ID"
                    );
                    println!("{}", "-".repeat(86));
                    for m in monitors {
                        println!(
                            "{:<10} {:<26} {:<16} {:<8} {:<14} {}",
                            m.id.short(),
                            truncate(&m.config.name, 25),
                            format!(
                                "{}x{}@{:.0}",
                                m.config.width, m.config.height, m.config.refresh_rate_hz
                            ),
                            if m.config.hidpi { "yes" } else { "no" },
                            m.status.to_string(),
                            m.os_display_id.unwrap_or_else(|| "-".to_string())
                        );
                    }
                    Ok(())
                }
                Commands::Update {
                    id,
                    name,
                    width,
                    height,
                    refresh,
                    scale,
                    hidpi,
                    x,
                    y,
                } => {
                    let resolved = manager.resolve_id(&id)?;
                    let current = manager
                        .list()?
                        .into_iter()
                        .find(|m| m.id == resolved)
                        .ok_or_else(|| anyhow!("monitor disappeared"))?;
                    let mut cfg = current.config;
                    if let Some(n) = name {
                        cfg.name = n;
                    }
                    if let Some(w) = width {
                        cfg.width = w;
                    }
                    if let Some(h) = height {
                        cfg.height = h;
                    }
                    if let Some(r) = refresh {
                        cfg.refresh_rate_hz = r;
                    }
                    if let Some(s) = scale {
                        cfg.scale = s;
                    }
                    if let Some(hd) = hidpi {
                        cfg.hidpi = hd;
                    }
                    if let Some(px) = x {
                        cfg.position.x = px;
                    }
                    if let Some(py) = y {
                        cfg.position.y = py;
                    }
                    let updated = manager.update(&resolved, cfg)?;
                    if cli.json {
                        println!("{}", serde_json::to_string_pretty(&updated)?);
                    } else {
                        println!(
                            "Updated monitor {} -> {}x{} @ {:.0}Hz ({})",
                            updated.id.short(),
                            updated.config.width,
                            updated.config.height,
                            updated.config.refresh_rate_hz,
                            updated.status
                        );
                    }
                    Ok(())
                }
                Commands::Remove { id } => {
                    let resolved = manager.resolve_id(&id)?;
                    manager.remove(&resolved)?;
                    if cli.json {
                        println!("{{\"removed\":\"{resolved}\"}}");
                    } else {
                        println!("Removed monitor {}.", resolved.short());
                    }
                    Ok(())
                }
                Commands::Clear => {
                    let count = manager.remove_all()?;
                    if cli.json {
                        println!("{{\"removed_count\":{count}}}");
                    } else {
                        println!("Removed {count} virtual monitor(s).");
                    }
                    Ok(())
                }
                _ => unreachable!(),
            }
        }
    }
}

fn cmd_presets(aspect: Option<&str>, show_modes: bool, json: bool) -> Result<()> {
    let presets: Vec<_> = builtin_presets()
        .iter()
        .filter(|p| match aspect {
            Some(a) => p.aspect_ratio.short_label().eq_ignore_ascii_case(a.trim()),
            None => true,
        })
        .collect();

    if json {
        let items: Vec<_> = presets
            .iter()
            .map(|p| {
                let modes = p.generate_modes(p.default_refresh_hz, p.hidpi_recommended);
                serde_json::json!({
                    "id": p.id,
                    "label": p.label,
                    "aspect_ratio": p.aspect_ratio.short_label(),
                    "default_width": p.default_width,
                    "default_height": p.default_height,
                    "max_width": p.max_width,
                    "max_height": p.max_height,
                    "hidpi_recommended": p.hidpi_recommended,
                    "description": p.description,
                    "modes": modes,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }

    println!(
        "{:<18} {:<8} {:<14} {:<14} {:<6} {}",
        "ID", "ASPECT", "DEFAULT", "MAX BACKING", "HiDPI", "LABEL"
    );
    println!("{}", "-".repeat(92));
    for p in presets {
        println!(
            "{:<18} {:<8} {:<14} {:<14} {:<6} {}",
            p.id,
            p.aspect_ratio.short_label(),
            format!("{}x{}", p.default_width, p.default_height),
            format!("{}x{}", p.max_width, p.max_height),
            if p.hidpi_recommended { "yes" } else { "no" },
            p.label
        );
        if show_modes {
            let modes = p.generate_modes(p.default_refresh_hz, p.hidpi_recommended);
            let list: Vec<String> = modes
                .iter()
                .map(|m| format!("{}x{}", m.width, m.height))
                .collect();
            println!("    modes: {}", list.join(", "));
        }
    }
    Ok(())
}

fn cmd_backends(json: bool) -> Result<()> {
    let entries: Vec<_> = BackendKind::all_concrete()
        .iter()
        .filter_map(|&kind| {
            let b = create_backend(kind).ok()?;
            Some((kind, b.capabilities(), b.diagnose().available))
        })
        .collect();

    if json {
        let items: Vec<_> = entries
            .iter()
            .map(|(kind, caps, avail)| {
                serde_json::json!({
                    "backend": kind.as_str(),
                    "name": kind.display_name(),
                    "available": avail,
                    "capabilities": caps,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&items)?);
        return Ok(());
    }

    println!(
        "{:<24} {:<7} {:<8} {:<8} {:<8} {}",
        "BACKEND", "READY", "HiDPI", "DRIVER", "PRIV", "NOTES"
    );
    println!("{}", "-".repeat(96));
    for (kind, caps, avail) in entries {
        println!(
            "{:<24} {:<7} {:<8} {:<8} {:<8} {}",
            kind.as_str(),
            if avail { "yes" } else { "no" },
            if caps.supports_hidpi { "yes" } else { "no" },
            if caps.requires_driver_install { "yes" } else { "no" },
            if caps.requires_elevated_privileges { "admin" } else { "user" },
            truncate(&caps.notes, 38)
        );
    }
    Ok(())
}

fn cmd_doctor(json: bool) -> Result<()> {
    let report = diagnose_all();
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("VirtMon System Diagnostics (OS: {})\n", std::env::consts::OS);
    for d in report {
        let icon = if d.available { "[OK]" } else { "[--]" };
        println!("{icon} {} — {}", d.backend.display_name(), d.summary);
        for line in d.details {
            println!("     • {line}");
        }
        if let Some(hint) = d.install_hint {
            println!("     → Setup: {hint}");
        }
        println!();
    }
    Ok(())
}

fn truncate(s: &str, max_len: usize) -> String {
    if s.chars().count() <= max_len {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_len.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
