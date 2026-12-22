#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod inspector;
#[cfg(windows)]
mod smoke;
mod theme;

use eframe::egui;
use std::path::PathBuf;

fn icon() -> egui::IconData {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let u = (x as f32 - 31.5).abs();
            let v = (y as f32 - 31.5).abs();
            let alpha = if (u - 16.).max(0.).hypot((v - 16.).max(0.)) < 16. {
                255
            } else {
                0
            };
            let mark = u < 20.
                && ((y as f32 - 12. - u * 0.5).abs() < 2.4
                    || [32., 42., 52.]
                        .iter()
                        .any(|offset| (y as f32 + u * 0.5 - offset).abs() < 2.35));
            rgba.extend(if mark {
                [18, 41, 43, 255]
            } else {
                [100, 224, 193, alpha]
            });
        }
    }
    egui::IconData {
        rgba,
        width: 64,
        height: 64,
    }
}
fn main() -> anyhow::Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    #[cfg(windows)]
    if args.first().is_some_and(|p| p.as_os_str() == "--smoke") {
        anyhow::ensure!(args.len() == 3, "Use --smoke GAME_ROOT NEW_OUTPUT_FOLDER");
        return smoke::run(&args[1], &args[2]);
    }
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        multisampling: 4,
        viewport: egui::ViewportBuilder::default()
            .with_icon(icon())
            .with_inner_size([1440., 880.])
            .with_min_inner_size([980., 600.]),
        ..Default::default()
    };
    eframe::run_native(
        "RPF9 Explorer",
        opts,
        Box::new(move |cc| {
            let mut app = app::App::new(&cc.egui_ctx);
            if let Some(path) = args.into_iter().next() {
                app.open(path)
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
