use crate::model::{DisplayMode, VirtualMonitorConfig};
use serde::{Deserialize, Serialize};

/// Aspect ratio category modeled after BetterDummy / BetterDisplay's dummy preset catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AspectRatio {
    #[serde(rename = "16:9")]
    Ratio16x9,
    #[serde(rename = "16:10")]
    Ratio16x10,
    #[serde(rename = "21:9")]
    Ratio21x9,
    #[serde(rename = "32:9")]
    Ratio32x9,
    #[serde(rename = "3:2")]
    Ratio3x2,
    #[serde(rename = "4:3")]
    Ratio4x3,
    #[serde(rename = "5:4")]
    Ratio5x4,
    #[serde(rename = "1:1")]
    Ratio1x1,
    #[serde(rename = "9:16")]
    Portrait9x16,
    #[serde(rename = "9:19.5")]
    PortraitMobile,
}

impl AspectRatio {
    pub fn label(&self) -> &'static str {
        match self {
            AspectRatio::Ratio16x9 => "16:9 (Widescreen)",
            AspectRatio::Ratio16x10 => "16:10 (MacBook / Studio)",
            AspectRatio::Ratio21x9 => "21:9 (Ultrawide)",
            AspectRatio::Ratio32x9 => "32:9 (Super Ultrawide)",
            AspectRatio::Ratio3x2 => "3:2 (Surface / Pro Display)",
            AspectRatio::Ratio4x3 => "4:3 (Classic / iPad)",
            AspectRatio::Ratio5x4 => "5:4 (Legacy Square-ish)",
            AspectRatio::Ratio1x1 => "1:1 (Square)",
            AspectRatio::Portrait9x16 => "9:16 (Vertical Monitor)",
            AspectRatio::PortraitMobile => "9:19.5 (Mobile / Sidecar)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            AspectRatio::Ratio16x9 => "16:9",
            AspectRatio::Ratio16x10 => "16:10",
            AspectRatio::Ratio21x9 => "21:9",
            AspectRatio::Ratio32x9 => "32:9",
            AspectRatio::Ratio3x2 => "3:2",
            AspectRatio::Ratio4x3 => "4:3",
            AspectRatio::Ratio5x4 => "5:4",
            AspectRatio::Ratio1x1 => "1:1",
            AspectRatio::Portrait9x16 => "9:16",
            AspectRatio::PortraitMobile => "9:19.5",
        }
    }

    pub fn all() -> &'static [AspectRatio] {
        &[
            AspectRatio::Ratio16x9,
            AspectRatio::Ratio16x10,
            AspectRatio::Ratio21x9,
            AspectRatio::Ratio32x9,
            AspectRatio::Ratio3x2,
            AspectRatio::Ratio4x3,
            AspectRatio::Ratio5x4,
            AspectRatio::Ratio1x1,
            AspectRatio::Portrait9x16,
            AspectRatio::PortraitMobile,
        ]
    }
}

/// Predefined virtual display preset inspired by BetterDummy's resolution lists.
///
/// Each preset defines a maximum backing pixel resolution (`max_width` × `max_height`)
/// and a default logical HiDPI resolution (`default_width` × `default_height`), along
/// with a family of scaled resolutions sharing the same aspect ratio.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolutionPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub aspect_ratio: AspectRatio,
    pub default_width: u32,
    pub default_height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub default_refresh_hz: f64,
    pub default_diagonal_inches: f64,
    pub hidpi_recommended: bool,
    pub description: &'static str,
}

impl ResolutionPreset {
    /// Generates a full `CGVirtualDisplayMode`-style resolution list for this aspect ratio.
    ///
    /// On macOS, passing multiple modes with `hiDPI = true` allows WindowServer to expose
    /// crisp Retina scaling steps across the aspect ratio (the exact approach used by
    /// BetterDummy / BetterDisplay). On Windows (MttVDD) and Linux, the same list populates
    /// driver mode entries (`vdd_settings.xml` / `xrandr` modelines).
    pub fn generate_modes(&self, refresh_rate_hz: f64, hidpi: bool) -> Vec<DisplayMode> {
        let mut modes = Vec::new();
        let steps = aspect_ratio_steps(self.aspect_ratio);

        for &(w, h) in steps {
            if w <= self.max_width && h <= self.max_height {
                modes.push(DisplayMode::new(w, h, refresh_rate_hz, hidpi));
            }
        }

        // Ensure the preset's own backing and default resolutions are always present.
        if !modes
            .iter()
            .any(|m| m.width == self.default_width && m.height == self.default_height)
        {
            modes.push(DisplayMode::new(
                self.default_width,
                self.default_height,
                refresh_rate_hz,
                hidpi,
            ));
        }
        if !modes
            .iter()
            .any(|m| m.width == self.max_width && m.height == self.max_height)
        {
            modes.push(DisplayMode::new(
                self.max_width,
                self.max_height,
                refresh_rate_hz,
                hidpi,
            ));
        }

        // Sort descending by pixel area so native/max mode appears first.
        modes.sort_by(|a, b| (b.width * b.height).cmp(&(a.width * a.height)));
        modes.dedup_by(|a, b| a.width == b.width && a.height == b.height && a.hidpi == b.hidpi);
        modes
    }

    /// Converts this preset into a ready-to-use `VirtualMonitorConfig`.
    pub fn to_config(&self, name: Option<String>, refresh_rate_hz: Option<f64>) -> VirtualMonitorConfig {
        let hz = refresh_rate_hz.unwrap_or(self.default_refresh_hz);
        let hidpi = self.hidpi_recommended;
        let modes = self.generate_modes(hz, hidpi);

        VirtualMonitorConfig {
            name: name.unwrap_or_else(|| format!("VirtMon {}", self.label)),
            width: self.default_width,
            height: self.default_height,
            refresh_rate_hz: hz,
            scale: if hidpi { 2.0 } else { 1.0 },
            hidpi,
            diagonal_inches: self.default_diagonal_inches,
            preset_id: Some(self.id.to_string()),
            modes,
            ..VirtualMonitorConfig::default()
        }
    }
}

/// Complete BetterDummy-inspired resolution preset catalog.
pub fn builtin_presets() -> &'static [ResolutionPreset] {
    &[
        // 16:9 Widescreen
        ResolutionPreset {
            id: "16-9-hd",
            label: "16:9 HD (720p)",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 1280,
            default_height: 720,
            max_width: 2560,
            max_height: 1440,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 24.0,
            hidpi_recommended: true,
            description: "Compact 720p logical (1440p HiDPI backing) for streaming & remote access",
        },
        ResolutionPreset {
            id: "16-9-1080p",
            label: "16:9 Full HD (1080p)",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 1920,
            default_height: 1080,
            max_width: 3840,
            max_height: 2160,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 27.0,
            hidpi_recommended: true,
            description: "Full HD logical with 4K HiDPI backing (ideal for mirroring to 1080p/1440p)",
        },
        ResolutionPreset {
            id: "16-9-1440p",
            label: "16:9 QHD (1440p)",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 2560,
            default_height: 1440,
            max_width: 5120,
            max_height: 2880,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 27.0,
            hidpi_recommended: true,
            description: "QHD / 5K Retina dummy (BetterDummy's signature preset for crisp 1440p HiDPI)",
        },
        ResolutionPreset {
            id: "16-9-4k",
            label: "16:9 4K UHD",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 3840,
            default_height: 2160,
            max_width: 7680,
            max_height: 4320,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 32.0,
            hidpi_recommended: true,
            description: "4K UHD with 8K maximum backing buffer for HiDPI scaling",
        },
        ResolutionPreset {
            id: "16-9-5k",
            label: "16:9 5K Studio",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 5120,
            default_height: 2880,
            max_width: 5120,
            max_height: 2880,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 27.0,
            hidpi_recommended: true,
            description: "Apple Studio Display native 5K (2560x1440 @ 2x HiDPI)",
        },
        ResolutionPreset {
            id: "16-9-6k",
            label: "16:9 6K Pro Display",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 6016,
            default_height: 3384,
            max_width: 6016,
            max_height: 3384,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 32.0,
            hidpi_recommended: true,
            description: "Apple Pro Display XDR native 6K (3008x1692 @ 2x HiDPI)",
        },
        ResolutionPreset {
            id: "16-9-8k",
            label: "16:9 8K UHD",
            aspect_ratio: AspectRatio::Ratio16x9,
            default_width: 7680,
            default_height: 4320,
            max_width: 7680,
            max_height: 4320,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 32.0,
            hidpi_recommended: false,
            description: "Maximum 8K UHD desktop surface",
        },
        // 16:10 MacBook / Studio
        ResolutionPreset {
            id: "16-10-1200p",
            label: "16:10 WUXGA (1920×1200)",
            aspect_ratio: AspectRatio::Ratio16x10,
            default_width: 1920,
            default_height: 1200,
            max_width: 3840,
            max_height: 2400,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 24.0,
            hidpi_recommended: true,
            description: "16:10 productivity display with 3840x2400 HiDPI backing",
        },
        ResolutionPreset {
            id: "16-10-1600p",
            label: "16:10 WQXGA (2560×1600)",
            aspect_ratio: AspectRatio::Ratio16x10,
            default_width: 2560,
            default_height: 1600,
            max_width: 5120,
            max_height: 3200,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 16.0,
            hidpi_recommended: true,
            description: "Classic MacBook Pro 16:10 Retina aspect ratio",
        },
        ResolutionPreset {
            id: "16-10-1800p",
            label: "16:10 Retina (2880×1800)",
            aspect_ratio: AspectRatio::Ratio16x10,
            default_width: 2880,
            default_height: 1800,
            max_width: 5760,
            max_height: 3600,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 16.0,
            hidpi_recommended: true,
            description: "High-density 16:10 laptop display preset",
        },
        // 21:9 Ultrawide
        ResolutionPreset {
            id: "21-9-uwfhd",
            label: "21:9 UW-FHD (2560×1080)",
            aspect_ratio: AspectRatio::Ratio21x9,
            default_width: 2560,
            default_height: 1080,
            max_width: 5120,
            max_height: 2160,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 34.0,
            hidpi_recommended: true,
            description: "21:9 Ultrawide with 5K2K HiDPI backing",
        },
        ResolutionPreset {
            id: "21-9-uwqhd",
            label: "21:9 UW-QHD (3440×1440)",
            aspect_ratio: AspectRatio::Ratio21x9,
            default_width: 3440,
            default_height: 1440,
            max_width: 6880,
            max_height: 2880,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 34.0,
            hidpi_recommended: true,
            description: "Popular 34\" ultrawide with crisp HiDPI scaling steps",
        },
        ResolutionPreset {
            id: "21-9-5k2k",
            label: "21:9 5K2K (5120×2160)",
            aspect_ratio: AspectRatio::Ratio21x9,
            default_width: 5120,
            default_height: 2160,
            max_width: 5120,
            max_height: 2160,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 40.0,
            hidpi_recommended: true,
            description: "Ultra-sharp 40\" 5K2K ultrawide",
        },
        // 32:9 Super Ultrawide
        ResolutionPreset {
            id: "32-9-dfhd",
            label: "32:9 DFHD (3840×1080)",
            aspect_ratio: AspectRatio::Ratio32x9,
            default_width: 3840,
            default_height: 1080,
            max_width: 5120,
            max_height: 1440,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 49.0,
            hidpi_recommended: true,
            description: "Dual-1080p super ultrawide dummy",
        },
        ResolutionPreset {
            id: "32-9-dqhd",
            label: "32:9 DQHD (5120×1440)",
            aspect_ratio: AspectRatio::Ratio32x9,
            default_width: 5120,
            default_height: 1440,
            max_width: 7680,
            max_height: 2160,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 49.0,
            hidpi_recommended: true,
            description: "49\" dual-QHD super ultrawide (Samsung Odyssey class)",
        },
        // 3:2 Productivity
        ResolutionPreset {
            id: "3-2-2160x1440",
            label: "3:2 MateView / Surface (2160×1440)",
            aspect_ratio: AspectRatio::Ratio3x2,
            default_width: 2160,
            default_height: 1440,
            max_width: 3840,
            max_height: 2560,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 28.0,
            hidpi_recommended: true,
            description: "Tall 3:2 productivity aspect ratio",
        },
        ResolutionPreset {
            id: "3-2-3000x2000",
            label: "3:2 HiDPI (3000×2000)",
            aspect_ratio: AspectRatio::Ratio3x2,
            default_width: 3000,
            default_height: 2000,
            max_width: 4500,
            max_height: 3000,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 15.0,
            hidpi_recommended: true,
            description: "Surface Book / high-DPI 3:2 preset",
        },
        // 4:3 Classic / iPad
        ResolutionPreset {
            id: "4-3-ipad",
            label: "4:3 iPad / Sidecar (2048×1536)",
            aspect_ratio: AspectRatio::Ratio4x3,
            default_width: 2048,
            default_height: 1536,
            max_width: 4096,
            max_height: 3072,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 12.9,
            hidpi_recommended: true,
            description: "iPad Pro / classic 4:3 tablet mirroring dummy",
        },
        // 5:4 Legacy
        ResolutionPreset {
            id: "5-4-sxga",
            label: "5:4 SXGA (1280×1024)",
            aspect_ratio: AspectRatio::Ratio5x4,
            default_width: 1280,
            default_height: 1024,
            max_width: 2560,
            max_height: 2048,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 19.0,
            hidpi_recommended: true,
            description: "Classic 5:4 display ratio",
        },
        // 1:1 Square
        ResolutionPreset {
            id: "1-1-dualup",
            label: "1:1 Square (2048×2048)",
            aspect_ratio: AspectRatio::Ratio1x1,
            default_width: 2048,
            default_height: 2048,
            max_width: 4096,
            max_height: 4096,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 28.0,
            hidpi_recommended: true,
            description: "Square coding/dashboard virtual monitor",
        },
        // 9:16 Portrait
        ResolutionPreset {
            id: "9-16-1080x1920",
            label: "9:16 Vertical FHD (1080×1920)",
            aspect_ratio: AspectRatio::Portrait9x16,
            default_width: 1080,
            default_height: 1920,
            max_width: 2160,
            max_height: 3840,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 27.0,
            hidpi_recommended: true,
            description: "Rotated portrait monitor for docs, chat, and vertical video",
        },
        ResolutionPreset {
            id: "9-16-1440x2560",
            label: "9:16 Vertical QHD (1440×2560)",
            aspect_ratio: AspectRatio::Portrait9x16,
            default_width: 1440,
            default_height: 2560,
            max_width: 2880,
            max_height: 5120,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 27.0,
            hidpi_recommended: true,
            description: "High-res portrait monitor with 5K vertical backing",
        },
        // 9:19.5 Mobile
        ResolutionPreset {
            id: "9-19-5-mobile",
            label: "9:19.5 Mobile (1170×2532)",
            aspect_ratio: AspectRatio::PortraitMobile,
            default_width: 1170,
            default_height: 2532,
            max_width: 1290,
            max_height: 2796,
            default_refresh_hz: 60.0,
            default_diagonal_inches: 6.1,
            hidpi_recommended: true,
            description: "Phone-proportioned screen for mobile streaming & previews",
        },
    ]
}

/// Lookup a built-in preset by exact ID (case-insensitive).
pub fn find_preset(id: &str) -> Option<&'static ResolutionPreset> {
    let needle = id.trim().to_ascii_lowercase();
    builtin_presets()
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&needle))
}

/// Filter presets by aspect ratio.
pub fn presets_for_aspect(aspect: AspectRatio) -> Vec<&'static ResolutionPreset> {
    builtin_presets()
        .iter()
        .filter(|p| p.aspect_ratio == aspect)
        .collect()
}

/// Resolution scaling ladders per aspect ratio (inspired by BetterDummy's resolution menus).
fn aspect_ratio_steps(aspect: AspectRatio) -> &'static [(u32, u32)] {
    match aspect {
        AspectRatio::Ratio16x9 => &[
            (1024, 576),
            (1280, 720),
            (1366, 768),
            (1600, 900),
            (1920, 1080),
            (2048, 1152),
            (2560, 1440),
            (3008, 1692),
            (3200, 1800),
            (3840, 2160),
            (4096, 2304),
            (5120, 2880),
            (6016, 3384),
            (7680, 4320),
        ],
        AspectRatio::Ratio16x10 => &[
            (1280, 800),
            (1440, 900),
            (1680, 1050),
            (1920, 1200),
            (2048, 1280),
            (2560, 1600),
            (2880, 1800),
            (3360, 2100),
            (3840, 2400),
            (5120, 3200),
            (5760, 3600),
        ],
        AspectRatio::Ratio21x9 => &[
            (1920, 810),
            (2560, 1080),
            (3008, 1280),
            (3440, 1440),
            (3840, 1600),
            (5120, 2160),
            (6880, 2880),
        ],
        AspectRatio::Ratio32x9 => &[
            (2560, 720),
            (3840, 1080),
            (5120, 1440),
            (7680, 2160),
        ],
        AspectRatio::Ratio3x2 => &[
            (1440, 960),
            (1920, 1280),
            (2160, 1440),
            (2400, 1600),
            (2736, 1824),
            (3000, 2000),
            (3840, 2560),
            (4500, 3000),
        ],
        AspectRatio::Ratio4x3 => &[
            (1024, 768),
            (1280, 960),
            (1600, 1200),
            (2048, 1536),
            (2560, 1920),
            (3200, 2400),
            (4096, 3072),
        ],
        AspectRatio::Ratio5x4 => &[
            (1024, 820),
            (1280, 1024),
            (1920, 1536),
            (2560, 2048),
        ],
        AspectRatio::Ratio1x1 => &[
            (1024, 1024),
            (1440, 1440),
            (2048, 2048),
            (2560, 2560),
            (4096, 4096),
        ],
        AspectRatio::Portrait9x16 => &[
            (720, 1280),
            (900, 1600),
            (1080, 1920),
            (1440, 2560),
            (2160, 3840),
            (2880, 5120),
        ],
        AspectRatio::PortraitMobile => &[
            (828, 1792),
            (1170, 2532),
            (1290, 2796),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_lookup_and_mode_generation() {
        let preset = find_preset("16-9-1440p").expect("1440p preset should exist");
        let modes = preset.generate_modes(60.0, true);
        assert!(!modes.is_empty());
        assert!(modes.iter().any(|m| m.width == 2560 && m.height == 1440));
        assert!(modes.iter().any(|m| m.width == 5120 && m.height == 2880));
        assert!(modes.iter().all(|m| m.hidpi));
    }

    #[test]
    fn generated_configs_are_valid() {
        for preset in builtin_presets() {
            let cfg = preset.to_config(None, None);
            assert!(cfg.validate().is_ok(), "preset {} failed validation", preset.id);
        }
    }
}
