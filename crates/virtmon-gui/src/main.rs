mod app;
mod icon;
mod tray;

use app::VirtMonApp;
use eframe::egui;
use icon::generate_monitor_icon_rgba;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let (rgba, width, height) = generate_monitor_icon_rgba();
    let app_icon = egui::IconData {
        rgba,
        width,
        height,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VirtMon — Virtual Monitor Manager")
            .with_inner_size([1060.0, 680.0])
            .with_min_inner_size([780.0, 520.0])
            .with_icon(app_icon),
        ..Default::default()
    };

    eframe::run_native(
        "VirtMon",
        options,
        Box::new(|cc| Ok(Box::new(VirtMonApp::new(cc)))),
    )
}
