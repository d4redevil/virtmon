/// Generates a crisp 32x32 RGBA virtual monitor icon in pure Rust.
///
/// Avoids external image asset files and decoding dependencies while providing
/// matching icons for both the window titlebar and the OS system tray.
pub fn generate_monitor_icon_rgba() -> (Vec<u8>, u32, u32) {
    const W: u32 = 32;
    const H: u32 = 32;
    let mut rgba = vec![0u8; (W * H * 4) as usize];

    let set_px = |buf: &mut [u8], x: u32, y: u32, r: u8, g: u8, b: u8, a: u8| {
        if x < W && y < H {
            let i = ((y * W + x) * 4) as usize;
            buf[i] = r;
            buf[i + 1] = g;
            buf[i + 2] = b;
            buf[i + 3] = a;
        }
    };

    // Monitor outer bezel (rounded rectangle corners omitted).
    for y in 4..23 {
        for x in 2..30 {
            let is_corner = (x == 2 || x == 29) && (y == 4 || y == 22);
            if !is_corner {
                set_px(&mut rgba, x, y, 226, 232, 240, 255);
            }
        }
    }

    // Inner display panel with subtle teal-to-indigo gradient.
    for y in 6..21 {
        for x in 4..28 {
            let t = (x - 4) as f32 / 24.0;
            let v = (y - 6) as f32 / 15.0;
            let r = (24.0 + 52.0 * t) as u8;
            let g = (118.0 + 68.0 * (1.0 - v)) as u8;
            let b = (210.0 + 35.0 * t) as u8;
            set_px(&mut rgba, x, y, r, g, b, 255);
        }
    }

    // Subtle "virtual" dashed inner frame inside screen.
    for x in (6..26).step_by(2) {
        set_px(&mut rgba, x, 8, 255, 255, 255, 190);
        set_px(&mut rgba, x, 18, 255, 255, 255, 190);
    }
    for y in (8..19).step_by(2) {
        set_px(&mut rgba, 6, y, 255, 255, 255, 190);
        set_px(&mut rgba, 25, y, 255, 255, 255, 190);
    }

    // Monitor stand neck.
    for y in 23..27 {
        for x in 13..19 {
            set_px(&mut rgba, x, y, 148, 163, 184, 255);
        }
    }

    // Monitor stand base.
    for y in 27..29 {
        for x in 9..23 {
            set_px(&mut rgba, x, y, 203, 213, 225, 255);
        }
    }

    (rgba, W, H)
}
