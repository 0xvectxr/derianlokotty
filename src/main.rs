#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

mod config;
mod glyphs;
mod kitty_graphics;
mod layout;
mod terminal;
mod view;

use std::sync::Arc;

use config::{BlurMode, Config};
use gpui::{
    App, AppContext as _, Bounds, SharedString, TitlebarOptions, WindowBackgroundAppearance,
    WindowBounds, WindowDecorations as GpuiDecorations, WindowOptions, px, size,
};
use terminal::TerminalBackend;
use view::TerminalView;

fn main() {
    let config = Config::load();
    let backend = match TerminalBackend::spawn(&config) {
        Ok(b) => Arc::new(b),
        Err(err) => {
            eprintln!("derianlokotty: {err}");
            std::process::exit(1);
        }
    };

    let app = gpui_platform::application();
    app.run(move |cx: &mut App| {
        let est_cell_w = config.font_size * 0.6;
        let est_cell_h = config.line_height.resolve(config.font_size * 1.15);
        let init_w = (config.initial_cols as f32 * est_cell_w
            + config.padding.left
            + config.padding.right
            + 12.0)
            .max(360.0);
        let init_h = (config.initial_rows as f32 * est_cell_h
            + config.padding.top
            + config.padding.bottom
            + if config.window_decorations.has_integrated_buttons() {
                28.0
            } else {
                0.0
            })
            .max(220.0);

        let dec = config.window_decorations;
        let (titlebar, window_decorations) = if dec.is_none() || dec.has_integrated_buttons() || !dec.has_title() {
            (
                Some(TitlebarOptions {
                    title: Some(SharedString::from(config.title.clone())),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                Some(GpuiDecorations::Client),
            )
        } else {
            (
                Some(TitlebarOptions {
                    title: Some(SharedString::from(config.title.clone())),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                Some(GpuiDecorations::Server),
            )
        };

        let window_background = match (config.blur_mode, config.background_opacity < 0.999) {
            (BlurMode::Acrylic, _) | (BlurMode::Kawase, _) => WindowBackgroundAppearance::Blurred,
            (BlurMode::None, true) => WindowBackgroundAppearance::Transparent,
            (BlurMode::None, false) => WindowBackgroundAppearance::Opaque,
        };

        let opts = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(init_w), px(init_h)),
                cx,
            ))),
            titlebar,
            window_decorations,
            window_background,
            is_resizable: dec.has_resize(),
            app_owns_titlebar_drag: dec.has_integrated_buttons(),
            focus: true,
            show: true,
            ..Default::default()
        };

        let cfg = config.clone();
        let be = backend.clone();
        cx.open_window(opts, move |window, cx| {
            cx.new(|cx| TerminalView::new(cfg, be, window, cx))
        })
        .detach();

        cx.activate(true);
    });
}
