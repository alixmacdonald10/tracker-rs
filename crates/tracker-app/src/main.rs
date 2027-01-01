//! The desktop window.

mod camera;
mod coastlines;
mod drawer;
mod globe;
mod overlay;
mod picture;
mod timeline;
mod view;

#[cfg(test)]
#[path = "../../tracker-catalogue/test-support/made_up_elements.rs"]
mod made_up_elements;

use gpui::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, prelude::*, px, size,
};

use view::{
    Analyse, DownloadCatalogue, ImageTime, NextGroup, NextImage, OpenFolder, PlayPause,
    PreviousGroup, PreviousImage, Quit, StepBack, StepForward, ToggleBox, ToggleCatalogue,
    ToggleGlobe, ToggleStreak, Tracker, TurnDown, TurnLeft, TurnRight, TurnUp, ZoomIn, ZoomOut,
};

// TODO: add a UI logo.
// TODO: add a splash screen at start up.
// TODO: support Windows and Linux. The libraries support them, but the window has never run
// there.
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
        KeyBinding::new("space", PlayPause, None),
        KeyBinding::new(",", StepBack, None),
        KeyBinding::new(".", StepForward, None),
        KeyBinding::new("0", ImageTime, None),
        KeyBinding::new("shift-left", TurnLeft, None),
        KeyBinding::new("shift-right", TurnRight, None),
        KeyBinding::new("shift-up", TurnUp, None),
        KeyBinding::new("shift-down", TurnDown, None),
        KeyBinding::new("=", ZoomIn, None),
        KeyBinding::new("-", ZoomOut, None),
        KeyBinding::new("a", Analyse, None),
        KeyBinding::new("b", ToggleBox, None),
        KeyBinding::new("s", ToggleStreak, None),
        KeyBinding::new("c", ToggleCatalogue, None),
        KeyBinding::new("d", DownloadCatalogue, None),
        KeyBinding::new("g", ToggleGlobe, None),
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

    let bounds = Bounds::centered(None, size(px(1360.0), px(800.0)), cx);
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
