//! INZONE for Windows: a small, fast, quiet web browser built in Rust on the
//! WebView2 engine already on every Windows 10/11 PC.

// A release build is a windowed app: no console flashes next to it. Debug
// builds keep the console so logs are visible while developing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod audio;
mod control;
mod downloads;
mod extensions;
mod filters;
mod i18n;
mod keys;
mod logic;
mod motion;
mod net;
mod netblock;
mod scripts;
mod scriptlets;
mod store;
mod theme;
mod ui;
mod update;
mod webstore;
mod widgets;
mod wvsettings;

use eframe::egui;

use crate::app::App;
use crate::store::Store;

fn main() -> eframe::Result {
    // `inzone.exe --mcp` is the bridge an agent's MCP client launches: it
    // speaks MCP on stdio and forwards to the running browser.
    if std::env::args().skip(1).any(|a| a == "--mcp") {
        let _ = control::mcp_main();
        return Ok(());
    }
    let store = Store::discover();
    let prefs = store.load_prefs();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("INZONE")
        .with_app_id("INZONE")
        .with_decorations(false)
        .with_transparent(false)
        .with_inner_size([
            prefs.window.width.clamp(360.0, 3840.0),
            prefs.window.height.clamp(320.0, 2160.0),
        ])
        .with_min_inner_size([360.0, 320.0]);
    if let (Some(x), Some(y)) = (prefs.window.x, prefs.window.y) {
        viewport = viewport.with_position([x, y]);
    }
    if prefs.window.maximized {
        viewport = viewport.with_maximized(true);
    }
    if let Some(icon) = app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: prefs.window.x.is_none(),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "INZONE",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

/// The window and taskbar icon: the INZONE mark from the icon pack, compiled
/// into the binary (so a copied exe keeps its face), with a quiet drawn
/// fallback (a dark rounded square with a magnifier) if the file is missing.
fn app_icon() -> Option<egui::IconData> {
    const LOGO: &[u8] = include_bytes!("../Icon/inzone.png");
    decode_icon(LOGO).or_else(|| Some(drawn_icon()))
}

fn decode_icon(bytes: &[u8]) -> Option<egui::IconData> {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).ok()?;
    let rgba = image.to_rgba8();
    Some(egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

fn drawn_icon() -> egui::IconData {
    let size = 64u32;
    let s = size as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let corner = s * 0.22;
    let half = s * 0.5 - 2.0;
    let ring = (s * 0.44, s * 0.425);
    let ring_r = s * 0.195;
    let ring_w = s * 0.058;
    let handle_from = (s * 0.575, s * 0.56);
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let i = ((y * size + x) * 4) as usize;
            // Rounded-square signed distance.
            let qx = (px - s * 0.5).abs() - (half - corner);
            let qy = (py - s * 0.5).abs() - (half - corner);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt()
                + qx.max(qy).min(0.0)
                - corner;
            let cover = (0.5 - d).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let rd = ((px - ring.0).powi(2) + (py - ring.1).powi(2)).sqrt();
            let on_ring = ((rd - ring_r).abs() - ring_w * 0.5) < 0.0;
            let hx = px - handle_from.0;
            let hy = py - handle_from.1;
            let along = (hx + hy) * std::f32::consts::FRAC_1_SQRT_2;
            let across = ((hx - hy) * std::f32::consts::FRAC_1_SQRT_2).abs();
            let on_handle = along > -s * 0.01 && along < s * 0.135 && across < ring_w * 0.5;
            let glyph = on_ring || on_handle;
            let (r, g, b) = if glyph { (246, 246, 248) } else { (23, 23, 26) };
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = (cover * 255.0) as u8;
        }
    }
    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}
