//! The globe, the time bar, the controls for both, and when they are out.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnimationExt, AnyElement, Bounds, Context, Div, DragMoveEvent, Empty, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollEvent, SpringAnimation, SpringConfig, Stateful, Task,
    Window, canvas, div, fill, point, prelude::*, px, relative, rgb, size,
};
use tracker_session::{Analysis, Instant, earth_angle};

use super::{
    ImageTime, PlayPause, SIDEBAR_WIDTH, StepBack, StepForward, ToggleGlobe, Tracker, TurnDown,
    TurnLeft, TurnRight, TurnUp, ZoomIn, ZoomOut,
    orbit::{Notes, drawn},
    theme::{
        LINE, MUTED, PANEL, RAISED, SECONDARY, TEXT, button, disabled_button, heading, swatch,
    },
};
use crate::{
    camera::Camera,
    coastlines::coastlines,
    drawer::Drawer,
    globe::{Globe, globe},
    timeline::{Timeline, offset_label, utc_label},
};

/// The time between two steps of play.
const FRAME: Duration = Duration::from_millis(16);
/// The time that one key press moves.
const KEY_STEP_S: f64 = 600.0;
/// One key press turns the globe as far as a drag of this length.
const KEY_TURN_PX: f64 = 30.0;
const KEY_ZOOM: f64 = 1.25;
/// The zoom for each pixel of scroll, as a power of e.
const ZOOM_PER_SCROLL_PX: f64 = 0.005;
const THUMB_PX: f32 = 12.0;
/// The least width of the column of the picture, until the globe is down to its third.
const MAIN_WIDTH: f32 = 360.0;
/// The most of its column that the words under the globe take. Longer text scrolls. A narrow
/// globe wraps them onto many lines, and they are the result, so they come before its size.
const NOTES_SHARE: f32 = 0.6;
/// The room of the distance under the globe: at the least its figure, at the most its name.
const DISTANCE_WIDTH: f32 = 130.0;
const DISTANCE_MAX_WIDTH: f32 = 260.0;
/// The height of one line of the words under the globe, and of the swatch beside it.
const NOTE_LINE_PX: f32 = 20.0;
/// The slide of the globe. It is damped enough that the globe does not go past its place.
const SLIDE: SpringConfig = SpringConfig::new(600.0, 49.0, 1.0);
/// More than the time bar needs, also when its words take three lines. The bar gets this part of
/// the slide as its height.
const TIME_BAR_ROOM_PX: f32 = 130.0;

/// A drag that started on the globe.
struct TurnDrag;

/// A drag that started on the time slider.
struct SlideDrag;

/// What the globe and the time bar hold.
pub(super) struct Sky {
    camera: Camera,
    timeline: Timeline,
    coastlines: Rc<[Vec<[f64; 3]>]>,
    /// Where the pointer was at the last step of a drag of the globe.
    pointer: Point<Pixels>,
    /// Where the slider was last drawn.
    slider: Rc<Cell<Bounds<Pixels>>>,
    /// Moves the time while it plays. Dropping it stops it.
    ticking: Option<Task<()>>,
    drawer: Drawer,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            timeline: Timeline::default(),
            coastlines: coastlines().into(),
            pointer: Point::default(),
            slider: Rc::default(),
            ticking: None,
            drawer: Drawer::default(),
        }
    }
}

impl Tracker {
    /// The time that the slider counts from: the start of the shown group.
    fn epoch(&self) -> Option<Instant> {
        self.shown_group().first().map(|file| file.start)
    }

    /// Puts the time back to the start of the shown group, and stops play.
    pub(super) fn reset_time(&mut self) {
        self.sky.timeline = Timeline::default();
        self.sky.ticking = None;
    }

    fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.epoch().is_none() {
            return;
        }
        self.sky.timeline.toggle_play();
        self.sky.ticking = self.sky.timeline.playing().then(|| Self::tick(cx));
        cx.notify();
    }

    /// Moves the time on until play stops.
    fn tick(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let mut last = cx.background_executor().now();
            loop {
                cx.background_executor().timer(FRAME).await;
                let now = cx.background_executor().now();
                let playing = this.update(cx, |this, cx| {
                    this.sky.timeline.advance(now - last);
                    cx.notify();
                    this.sky.timeline.playing()
                });
                // The window is closed, or play is at its end.
                if !matches!(playing, Ok(true)) {
                    break;
                }
                last = now;
            }
        })
    }

    /// Changes the time, which stops play. There is no time to change with no group.
    fn move_time(&mut self, change: impl FnOnce(&mut Timeline), cx: &mut Context<Self>) {
        if self.epoch().is_none() {
            return;
        }
        change(&mut self.sky.timeline);
        self.sky.ticking = None;
        cx.notify();
    }

    fn step_time(&mut self, by_s: f64, cx: &mut Context<Self>) {
        self.move_time(|time| time.seek(time.offset_s() + by_s), cx);
    }

    fn slide_to(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let slider = self.sky.slider.get();
        let place = place_at(x.into(), slider.left().into(), slider.size.width.into());
        self.move_time(|time| time.seek_place(place), cx);
    }

    fn turn(&mut self, right_px: f64, down_px: f64, cx: &mut Context<Self>) {
        self.sky.camera.drag(right_px, down_px);
        cx.notify();
    }

    fn zoom(&mut self, factor: f64, cx: &mut Context<Self>) {
        self.sky.camera.zoom_by(factor);
        cx.notify();
    }

    /// Opens the globe for the first time, when the shown group has streaks.
    pub(super) fn reveal_globe(&mut self) {
        let streaks = self.shown_analysis().map_or(0, Analysis::streaks);
        self.sky.drawer.reveal(streaks);
    }

    /// Hides or shows a globe that has opened.
    fn toggle_globe(&mut self, cx: &mut Context<Self>) {
        // A globe that is out of sight does not play.
        let now = self.sky.timeline.offset_s();
        self.move_time(|time| time.seek(now), cx);
        self.sky.drawer.toggle();
        cx.notify();
    }

    /// The button that hides and shows the globe, once it has opened.
    pub(super) fn globe_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let label = match self.sky.drawer {
            Drawer::Unopened => return None,
            Drawer::Open => "Hide globe",
            Drawer::Hidden => "Show globe",
        };
        let press = cx.listener(|this, _, _, cx| this.toggle_globe(cx));
        Some(button("toggle-globe", label, "G", false).on_click(press))
    }

    /// Adds what the keys of the globe and the time do to `root`. While the globe is not out,
    /// only the key that shows it does anything.
    pub(super) fn sky_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root =
            root.on_action(cx.listener(|this, _: &ToggleGlobe, _, cx| this.toggle_globe(cx)));
        if self.sky.drawer != Drawer::Open {
            return root;
        }
        root.on_action(cx.listener(|this, _: &PlayPause, _, cx| this.toggle_play(cx)))
            .on_action(cx.listener(|this, _: &StepBack, _, cx| this.step_time(-KEY_STEP_S, cx)))
            .on_action(cx.listener(|this, _: &StepForward, _, cx| this.step_time(KEY_STEP_S, cx)))
            .on_action(cx.listener(|this, _: &ImageTime, _, cx| {
                this.move_time(|time| time.seek(0.0), cx);
            }))
            .on_action(cx.listener(|this, _: &TurnLeft, _, cx| this.turn(-KEY_TURN_PX, 0.0, cx)))
            .on_action(cx.listener(|this, _: &TurnRight, _, cx| this.turn(KEY_TURN_PX, 0.0, cx)))
            .on_action(cx.listener(|this, _: &TurnUp, _, cx| this.turn(0.0, -KEY_TURN_PX, cx)))
            .on_action(cx.listener(|this, _: &TurnDown, _, cx| this.turn(0.0, KEY_TURN_PX, cx)))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| this.zoom(KEY_ZOOM, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| this.zoom(1.0 / KEY_ZOOM, cx)))
    }

    /// The globe, as it slides in from the right edge or out to it. `None` until it first
    /// opens.
    pub(super) fn globe_drawer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let out = self.sky.drawer.out()?;
        // The panel keeps its full width as it slides, so that the globe moves and does not grow.
        let width = px(globe_width(window.viewport_size().width.into()));
        let panel = self.globe_panel(cx).flex_none().w(width);
        let drawer = div().flex().flex_none().overflow_hidden().child(panel);
        Some(
            drawer.with_spring("globe-drawer", slide_to_out(out), move |drawer, shown| {
                drawer.w(width * shown)
            }),
        )
    }

    fn globe_panel(&self, cx: &mut Context<Self>) -> Div {
        // With no group there is no time, and the Earth is drawn with no turn.
        let (angle, orbits, notes) = match self.epoch() {
            Some(epoch) => {
                let time = epoch + seconds(self.sky.timeline.offset_s());
                let (orbits, notes) = drawn(&self.known_orbit(), epoch, time);
                (earth_angle(time), orbits, notes)
            }
            None => (0.0, Vec::new(), Notes::default()),
        };
        let scene = Globe {
            camera: self.sky.camera,
            coastlines: self.sky.coastlines.clone(),
            earth_angle: angle,
            orbits,
        };
        let view = div()
            .id("globe")
            .relative()
            .flex_1()
            .min_h_0()
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, _| {
                    this.sky.pointer = event.position;
                }),
            )
            .on_drag(TurnDrag, |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<TurnDrag>, _, cx| {
                let moved = event.event.position - this.sky.pointer;
                this.sky.pointer = event.event.position;
                let (right, down) = (f32::from(moved.x), f32::from(moved.y));
                this.turn(right.into(), down.into(), cx);
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                let up = f32::from(event.delta.pixel_delta(window.line_height()).y);
                this.zoom((f64::from(up) * ZOOM_PER_SCROLL_PX).exp(), cx);
            }))
            .child(globe(scene));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .border_l_1()
            .border_color(rgb(LINE))
            .child(
                heading("Globe").gap_2().child(
                    div()
                        .min_w_0()
                        .text_right()
                        .child("Drag to turn, scroll to zoom"),
                ),
            )
            .child(view)
            .child(notes_panel(self.shown.group, notes))
    }

    /// The time bar drives only the globe, so it comes and goes with it. `None` until the globe
    /// first opens.
    pub(super) fn time_bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let out = self.sky.drawer.out()?;
        let epoch = self.epoch();
        let timeline = self.sky.timeline;
        let play: AnyElement = if epoch.is_some() {
            let label = if timeline.playing() { "Pause" } else { "Play" };
            button("play", label, "Space", false)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)))
                .into_any_element()
        } else {
            disabled_button("Play", "Space").into_any_element()
        };
        let offset = epoch.map(|_| offset_label(timeline.offset_s()));
        let time = epoch.map(|epoch| utc_label(epoch + seconds(timeline.offset_s())));
        let apart = epoch.and_then(|epoch| self.apart(epoch + seconds(timeline.offset_s())));
        let end = |words: &'static str| {
            div()
                .flex_none()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(words)
        };
        let bar = div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(44.0))
            .px_3()
            .child(end("Time"))
            // Fixed widths, so that the slider does not move when a label changes.
            .child(fixed_width(112.0).child(play))
            .child(end("-24h"))
            .child(self.slider(cx))
            .child(end("+24h"))
            .child(fixed_width(64.0).children(offset))
            .child(fixed_width(168.0).text_color(rgb(SECONDARY)).children(time));
        let panel = div()
            .flex_none()
            .bg(rgb(PANEL))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(bar)
            .children(apart.map(|words| {
                div()
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .child(words)
            }));
        // A bar that goes at once moves the globe while the globe is still in view.
        let room = div().flex_none().overflow_hidden().child(panel);
        Some(
            room.with_spring("time-bar", slide_to_out(out), |room, shown| {
                room.max_h(px(TIME_BAR_ROOM_PX * shown))
            }),
        )
    }

    fn slider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let drawn_at = self.sky.slider.clone();
        #[allow(clippy::cast_possible_truncation)] // A screen place needs no more than `f32`.
        let thumb = self.epoch().map(|_| self.sky.timeline.place() as f32);
        div()
            .id("slider")
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(20.0))
            .when(thumb.is_some(), |slider| {
                slider
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            this.slide_to(event.position.x, cx);
                        }),
                    )
                    .on_drag(SlideDrag, |_, _, _, cx| cx.new(|_| Empty))
                    .on_drag_move(
                        cx.listener(|this, event: &DragMoveEvent<SlideDrag>, _, cx| {
                            this.slide_to(event.event.position.x, cx);
                        }),
                    )
            })
            .child(
                canvas(
                    move |bounds, _, _| drawn_at.set(bounds),
                    move |bounds, (), window, _| paint_slider(bounds, thumb, window),
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
    }
}

/// The words under the globe: a line for each orbit, its size in large figures, and what to
/// know about them.
fn notes_panel(group: usize, notes: Notes) -> Stateful<Div> {
    let legend = notes.legend.into_iter().map(|(mark, words)| {
        div()
            .flex()
            .items_start()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .h(px(NOTE_LINE_PX))
                    .child(swatch(mark, true)),
            )
            .child(div().flex_1().min_w_0().child(words))
    });
    let figure = |name: &'static str, value: String| {
        div()
            .min_w_0()
            .child(div().text_xs().text_color(rgb(MUTED)).child(name))
            .child(div().text_lg().child(value))
    };
    let figures = notes.figures.map(|(distance, tilt)| {
        div()
            .flex()
            .flex_wrap()
            .gap_x_4()
            .gap_y_2()
            .py_1()
            // In a narrow globe the long name wraps, and the tilt stays beside it while there
            // is room. The two values stay level.
            .items_end()
            .child(
                figure("Distance from the telescope at the images", distance)
                    .flex_grow_1()
                    .flex_basis(px(DISTANCE_WIDTH))
                    .max_w(px(DISTANCE_MAX_WIDTH)),
            )
            .child(figure("Tilt", tilt).flex_none())
    });
    let lines = notes
        .lines
        .into_iter()
        .map(|line| div().text_xs().text_color(rgb(SECONDARY)).child(line));
    div()
        .id(("orbit-notes", group))
        .flex_none()
        .max_h(relative(NOTES_SHARE))
        .overflow_y_scroll()
        .px_3()
        .py_2()
        .line_height(px(NOTE_LINE_PX))
        .children(legend)
        .children(figures)
        .children(lines)
}

/// The width of the globe in a window of width `window`. It takes half of what the list of
/// groups leaves. A narrow window takes the room from the globe, so that the names of the
/// candidates can still be read, but the globe keeps a third.
fn globe_width(window: f32) -> f32 {
    let room = (window - SIDEBAR_WIDTH).max(0.0);
    (room - MAIN_WIDTH).clamp(room / 3.0, room / 2.0)
}

/// The slide toward `out`. The first one starts from out of sight.
fn slide_to_out(out: f32) -> SpringAnimation<f32> {
    SpringAnimation::new(SLIDE).to(out).from(0.0)
}

/// A part of the time bar that is never cut into two lines: a taller bar moves the slider away
/// from the pointer.
fn fixed_width(width: f32) -> Div {
    div().flex_none().w(px(width)).whitespace_nowrap()
}

fn seconds(seconds: f64) -> tracker_session::Duration {
    tracker_session::Duration::from_seconds(seconds)
}

/// Draws the line of the slider, a mark at the time of the images, and the thumb. `thumb` is
/// its place from 0 to 1, or nothing where there is no time.
fn paint_slider(bounds: Bounds<Pixels>, thumb: Option<f32>, window: &mut Window) {
    let middle = bounds.center();
    let line = Bounds::new(
        point(bounds.left(), middle.y - px(2.0)),
        size(bounds.size.width, px(4.0)),
    );
    window.paint_quad(fill(line, rgb(RAISED)).corner_radii(px(2.0)));
    let mark = Bounds::new(
        point(middle.x - px(1.0), middle.y - px(6.0)),
        size(px(2.0), px(12.0)),
    );
    window.paint_quad(fill(mark, rgb(MUTED)));
    if let Some(place) = thumb {
        let radius = px(THUMB_PX / 2.0);
        let centre = thumb_centre(bounds.left().into(), bounds.size.width.into(), place);
        let corner = point(px(centre) - radius, middle.y - radius);
        let thumb = Bounds::new(corner, size(px(THUMB_PX), px(THUMB_PX)));
        window.paint_quad(fill(thumb, rgb(TEXT)).corner_radii(radius));
    }
}

/// How far the centre of the thumb can move in a slider of this width. A very narrow window
/// leaves no room, and the value stays above zero so that it can divide.
fn thumb_travel(width: f32) -> f32 {
    (width - THUMB_PX).max(1.0)
}

/// Where the centre of the thumb is drawn for a place from 0 to 1. All of the thumb stays
/// inside the slider, so that all of it takes the pointer.
fn thumb_centre(left: f32, width: f32, place: f32) -> f32 {
    left + THUMB_PX / 2.0 + thumb_travel(width) * place
}

/// The place on the slider of a pointer at `x`. The inverse of [`thumb_centre`].
fn place_at(x: f32, left: f32, width: f32) -> f64 {
    f64::from((x - left - THUMB_PX / 2.0) / thumb_travel(width))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    // A slider from 100 to 312. The thumb is 12 wide.
    #[rstest]
    #[case::left_end(0.0, 106.0)]
    #[case::middle(0.5, 206.0)]
    #[case::right_end(1.0, 306.0)]
    fn the_thumb_stays_inside_the_slider(#[case] place: f32, #[case] centre: f32) {
        assert!((thumb_centre(100.0, 212.0, place) - centre).abs() < 1e-3);
        assert!((place_at(centre, 100.0, 212.0) - f64::from(place)).abs() < 1e-6);
    }

    #[rstest]
    #[case::no_width(0.0)]
    #[case::as_wide_as_the_thumb(12.0)]
    fn a_slider_with_no_room_still_gives_a_place(#[case] width: f32) {
        assert!(place_at(6.0, 0.0, width).abs() < 1e-6);
    }

    #[rstest]
    #[case::default_window(1_360.0, 590.0)]
    #[case::the_least_that_halves(900.0, 360.0)]
    #[case::one_narrower(899.0, 359.0)]
    #[case::half_a_screen(735.0, 195.0)]
    #[case::a_third_at_the_least(630.0, 150.0)]
    #[case::no_room(100.0, 0.0)]
    fn a_narrow_window_takes_room_from_the_globe(#[case] window: f32, #[case] width: f32) {
        assert!((globe_width(window) - width).abs() < 0.01);
    }
}
