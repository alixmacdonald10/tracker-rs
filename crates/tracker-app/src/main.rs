//! The desktop window.

mod picture;
mod view;

use gpui::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};

use view::{NextGroup, NextImage, OpenFolder, PreviousGroup, PreviousImage, Quit, Tracker};

fn main() {
    gpui_platform::application().run(start);
}

fn start(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-o", OpenFolder, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("up", PreviousGroup, None),
        KeyBinding::new("down", NextGroup, None),
        KeyBinding::new("left", PreviousImage, None),
        KeyBinding::new("right", NextImage, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus([Menu::new("Tracker").items([
        MenuItem::action("Open folder…", OpenFolder),
        MenuItem::separator(),
        MenuItem::action("Quit Tracker", Quit),
    ])]);
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();

    let bounds = Bounds::centered(None, size(px(1100.0), px(720.0)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("Tracker".into()),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    cx.open_window(options, |window, cx| cx.new(|cx| Tracker::new(window, cx)))
        .detach_and_log_err(cx);
    cx.activate(true);
}
