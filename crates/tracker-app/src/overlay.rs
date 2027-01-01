//! The model's box and the measured streak, drawn over the picture of an image.

use gpui::{
    App, BorderStyle, Bounds, ContentMask, PathBuilder, Pixels, Point, SharedString, TextAlign,
    Window, canvas, outline, point, prelude::*, px, quad, rgb, size, transparent_black,
};
use tracker_session::{Detection, Streak};

use crate::globe::CATALOGUE;

pub const BOX_COLOUR: u32 = 0x00f2_c14e;
pub const STREAK_COLOUR: u32 = 0x004c_d9c0;
const STREAK_WIDTH_PX: f32 = 1.5;
/// The ring about each end of where the catalogue puts the object.
const PLACE_RADIUS_PX: f32 = 6.0;
/// The room between a label and the thing that it names.
const LABEL_GAP_PX: f32 = 2.0;

/// What to draw over the picture of one image of `width` by `height`.
#[derive(Debug, Clone, Copy)]
pub struct Overlay {
    pub width: usize,
    pub height: usize,
    pub detection: Option<Detection>,
    pub streak: Option<Streak>,
    /// Where the catalogue puts the object at the start and the end of the exposure.
    pub catalogue: Option<[[f64; 2]; 2]>,
    /// The model did not find this streak. The motion said where to look.
    pub filled_in: bool,
}

impl Overlay {
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let space = [bounds.size.width.into(), bounds.size.height.into()];
        let place = Place::of(self.width, self.height, space);
        let screen = |at: [f64; 2]| {
            let [x, y] = place.at(at);
            point(bounds.origin.x + px(x), bounds.origin.y + px(y))
        };
        #[allow(clippy::cast_precision_loss)] // An image side is small.
        let picture = Bounds::new(
            screen([-0.5, -0.5]),
            size(
                px(self.width as f32 * place.scale),
                px(self.height as f32 * place.scale),
            ),
        );

        // A box can reach past the edge, and the fit invents an end that is off the image.
        window.with_content_mask(Some(ContentMask { bounds: picture }), |window| {
            if let Some(found) = self.detection {
                let corner = screen([found.left, found.top]);
                let opposite = screen([found.right, found.bottom]);
                window.paint_quad(outline(
                    Bounds::from_corners(corner, opposite),
                    rgb(BOX_COLOUR),
                    BorderStyle::Solid,
                ));
            }
            if let Some(streak) = self.streak {
                let mut path = PathBuilder::stroke(px(STREAK_WIDTH_PX));
                path.move_to(screen(streak.start));
                path.line_to(screen(streak.end));
                // A line of no length does not build, and there is nothing to draw.
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(STREAK_COLOUR));
                }
            }
            for end in self.catalogue.into_iter().flatten() {
                let centre = screen(end);
                let radius = px(PLACE_RADIUS_PX);
                let corner = point(centre.x - radius, centre.y - radius);
                window.paint_quad(quad(
                    Bounds::new(corner, size(radius * 2.0, radius * 2.0)),
                    radius,
                    transparent_black(),
                    px(STREAK_WIDTH_PX),
                    rgb(CATALOGUE),
                    BorderStyle::Solid,
                ));
            }
        });

        if let Some(found) = self.detection {
            let above = screen([found.left, found.top]);
            let below = screen([found.left, found.bottom]);
            let text = format!("{:.2}", found.confidence);
            label(text.into(), above, below, bounds, BOX_COLOUR, window, cx);
        }
        if let (true, Some(streak)) = (self.filled_in, self.streak) {
            let (start, end) = (screen(streak.start), screen(streak.end));
            let left = start.x.min(end.x);
            let above = point(left, start.y.min(end.y));
            let below = point(left, start.y.max(end.y));
            let text = "Filled in, not detected".into();
            label(text, above, below, bounds, STREAK_COLOUR, window, cx);
        }
    }
}

/// Where a picture lies on the screen: its top left corner from that of the space it is given,
/// and the screen pixels for each image pixel. It keeps its shape and is in the middle, as
/// `ObjectFit::Contain` puts it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    left: f32,
    top: f32,
    scale: f32,
}

impl Place {
    #[allow(clippy::cast_precision_loss)] // An image side is small.
    fn of(width: usize, height: usize, space: [f32; 2]) -> Self {
        let (width, height) = (width as f32, height as f32);
        let scale = (space[0] / width).min(space[1] / height);
        Self {
            left: (space[0] - width * scale) / 2.0,
            top: (space[1] - height * scale) / 2.0,
            scale,
        }
    }

    /// The screen place of a column and row, where the centre of the first pixel is 0.
    #[allow(clippy::cast_possible_truncation)] // A screen place needs no more than `f32`.
    fn at(self, [column, row]: [f64; 2]) -> [f32; 2] {
        [
            self.left + (column as f32 + 0.5) * self.scale,
            self.top + (row as f32 + 0.5) * self.scale,
        ]
    }
}

/// Fills the space of the picture, which it must share.
pub fn overlay(marks: Overlay) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| marks.paint(bounds, window, cx),
    )
    .absolute()
    .inset_0()
    .size_full()
}

/// One line of text above `above`, or below `below` when there is no room above. It stays
/// inside `bounds`.
fn label(
    text: SharedString,
    above: Point<Pixels>,
    below: Point<Pixels>,
    bounds: Bounds<Pixels>,
    colour: u32,
    window: &mut Window,
    cx: &mut App,
) {
    let style = window.text_style();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let mut run = style.to_run(text.len());
    run.color = rgb(colour).into();
    let line = window
        .text_system()
        .shape_line(text, font_size, &[run], None);
    let height = window.line_height();
    let gap = px(LABEL_GAP_PX);
    let over = above.y - height - gap;
    let top = if over < bounds.top() {
        below.y + gap
    } else {
        over
    };
    let left = above
        .x
        .min(bounds.right() - line.width())
        .max(bounds.left());
    // A label that cannot be drawn is not worth a failure of the window.
    let _ = line.paint(point(left, top), height, TextAlign::Left, None, window, cx);
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::wider_than_the_picture([300.0, 100.0], 100.0, 0.0, 1.0)]
    #[case::taller_than_the_picture([100.0, 300.0], 0.0, 100.0, 1.0)]
    #[case::smaller([50.0, 50.0], 0.0, 0.0, 0.5)]
    #[case::larger([400.0, 200.0], 100.0, 0.0, 2.0)]
    fn puts_the_picture_in_the_middle_and_keeps_its_shape(
        #[case] space: [f32; 2],
        #[case] left: f32,
        #[case] top: f32,
        #[case] scale: f32,
    ) {
        assert_eq!(Place::of(100, 100, space), Place { left, top, scale });
    }

    #[test]
    fn a_picture_that_is_not_square_fits_its_longer_side() {
        let place = Place::of(200, 100, [100.0, 100.0]);

        assert_eq!(
            place,
            Place {
                left: 0.0,
                top: 25.0,
                scale: 0.5
            }
        );
    }

    #[test]
    fn a_pixel_is_drawn_at_its_centre() {
        let place = Place {
            left: 10.0,
            top: 20.0,
            scale: 4.0,
        };

        assert_eq!(place.at([0.0, 0.0]), [12.0, 22.0]);
        assert_eq!(place.at([2.0, 1.0]), [20.0, 26.0]);
    }
}
