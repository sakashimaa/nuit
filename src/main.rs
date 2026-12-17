#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cursor;
mod document;
mod gutter;
mod sidebar;
mod vim;
mod workspace;

use gpui_kit::{
    AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
    component::{Theme, ThemeMode},
    px, size,
};
use workspace::Workspace;

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);

            Theme::change(ThemeMode::Dark, None, cx);

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1100.), px(740.)), cx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(520.), px(320.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Nuit".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| Workspace::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
