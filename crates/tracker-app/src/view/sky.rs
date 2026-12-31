//! The globe, the time bar, and the controls for both.

use std::{cell::Cell, rc::Rc, time::Duration};

use gpui::{
    AnyElement, Bounds, Context, Div, DragMoveEvent, Empty, MouseButton, MouseDownEvent, Pixels,
    Point, ScrollEvent, Task, Window, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use tracker_session::{CircularOrbit, Instant, earth_angle};

use super::{
    ImageTime, LINE, MUTED, PANEL, PlayPause, SELECTED, StepBack, StepForward, TEXT, Tracker,
    TurnDown, TurnLeft, TurnRight, TurnUp, ZoomIn, ZoomOut, button, disabled_button,
};
use crate::{
    camera::Camera,
    coastlines::coastlines,
    globe::{Globe, OrbitPath, globe},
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

    /// Adds what the keys of the globe and the time do to `root`.
    pub(super) fn sky_actions(root: Div, cx: &mut Context<Self>) -> Div {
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

    pub(super) fn globe_panel(&self, cx: &mut Context<Self>) -> Div {
        // With no group there is no time, and the Earth is drawn with no turn.
        let (angle, orbit, note) = match self.epoch() {
            Some(epoch) => {
                let time = epoch + seconds(self.sky.timeline.offset_s());
                let matched = self.shown_match().and_then(|found| {
                    let path = OrbitPath::catalogue(&found.orbit, epoch, time)?;
                    let note = format!("Catalogue orbit of {}. No error bar.", found.name);
                    Some((path, note))
                });
                let (path, note) = matched.unwrap_or_else(|| {
                    let note = "Sample orbit, not from your images.".to_owned();
                    (OrbitPath::of(&sample_orbit(epoch), time), note)
                });
                (earth_angle(time), Some(path), Some(note))
            }
            None => (0.0, None, None),
        };
        let scene = Globe {
            camera: self.sky.camera,
            coastlines: self.sky.coastlines.clone(),
            earth_angle: angle,
            orbit,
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
                div()
                    .flex()
                    .justify_between()
                    .p_2()
                    .text_color(rgb(MUTED))
                    .child("GLOBE")
                    .child("drag to turn, scroll to zoom"),
            )
            .child(view)
            .children(note.map(|note| div().p_2().text_color(rgb(MUTED)).child(note)))
    }

    pub(super) fn time_bar(&self, cx: &mut Context<Self>) -> Div {
        let epoch = self.epoch();
        let timeline = self.sky.timeline;
        let play: AnyElement = if epoch.is_some() {
            let label = if timeline.playing() { "Pause" } else { "Play" };
            button("play", label, false)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)))
                .into_any_element()
        } else {
            disabled_button("Play").into_any_element()
        };
        let offset = epoch.map(|_| offset_label(timeline.offset_s()));
        let time = epoch.map(|epoch| utc_label(epoch + seconds(timeline.offset_s())));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .p_2()
            .bg(rgb(PANEL))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(div().text_color(rgb(MUTED)).child("TIME"))
            // Fixed widths, so that the slider does not move when a label changes.
            .child(fixed_width(64.0).child(play))
            .child(div().flex_none().text_color(rgb(MUTED)).child("-24h"))
            .child(self.slider(cx))
            .child(div().flex_none().text_color(rgb(MUTED)).child("+24h"))
            .child(fixed_width(70.0).children(offset))
            .child(fixed_width(160.0).text_color(rgb(MUTED)).children(time))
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

/// The made-up orbit that is drawn until there is a catalogue orbit or a fitted orbit. It is
/// high and a little tilted, as the objects in the images are.
fn sample_orbit(epoch: Instant) -> CircularOrbit {
    CircularOrbit {
        radius_km: 42_164.0,
        tilt_deg: 10.0,
        node_deg: 40.0,
        angle_deg: 0.0,
        epoch,
    }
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
    window.paint_quad(fill(line, rgb(SELECTED)).corner_radii(px(2.0)));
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
}
