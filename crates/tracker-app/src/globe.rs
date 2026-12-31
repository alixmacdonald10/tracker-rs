//! Draws the globe: the Earth, its coastlines, and an orbit with the object on it.

use std::rc::Rc;

use gpui::{
    BorderStyle, Bounds, ContentMask, PathBuilder, Pixels, Point, Window, canvas, fill, point,
    prelude::*, px, quad, rgb, rgba, size, transparent_black,
};
use tracker_session::{CircularOrbit, EARTH_RADIUS_KM, Instant};

use crate::camera::{Camera, Seen, pieces};

const OCEAN: u32 = 0x0017_2a3d;
const COAST: u32 = 0x006f_93ae;
const ORBIT: u32 = 0x00e0_a458;
/// The orbit colour, faint, for what the Earth hides.
const ORBIT_BEHIND: u32 = 0xe0a4_5848;
const OBJECT_RADIUS_PX: f32 = 5.0;

/// An orbit to draw, in Earth radii.
pub struct OrbitPath {
    pub ring: Vec<[f64; 3]>,
    pub object: [f64; 3],
}

impl OrbitPath {
    /// The whole orbit, and the place of the object on it at `time`.
    #[must_use]
    pub fn of(orbit: &CircularOrbit, time: Instant) -> Self {
        let radii = |km: [f64; 3]| km.map(|part| part / EARTH_RADIUS_KM);
        Self {
            ring: orbit.ring_km().into_iter().map(radii).collect(),
            object: radii(orbit.position_km(time)),
        }
    }
}

/// What the globe shows at one time.
pub struct Globe {
    pub camera: Camera,
    /// The coastlines, fixed to the Earth.
    pub coastlines: Rc<[Vec<[f64; 3]>]>,
    /// How far the Earth has turned, in radians.
    pub earth_angle: f64,
    pub orbit: Option<OrbitPath>,
}

impl Globe {
    #[allow(clippy::cast_possible_truncation)] // A screen place needs no more than `f32`.
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let half_side = f32::from(bounds.size.width.min(bounds.size.height)) / 2.0;
        let scale = self
            .camera
            .pixels_per_radius(half_side.into(), extent(self.orbit.as_ref()));
        let centre = bounds.center();
        let place = |seen: Seen| {
            point(
                centre.x + px((seen.right * scale) as f32),
                centre.y - px((seen.up * scale) as f32),
            )
        };
        let see = |point: &[f64; 3]| self.camera.see(*point);

        window.paint_quad(disc(centre, px(scale as f32), rgb(OCEAN)));

        let coasts = self.coastlines.iter().flat_map(|coast| {
            let seen: Vec<Seen> = coast
                .iter()
                .map(|fixed| see(&turned(*fixed, self.earth_angle)))
                .collect();
            pieces(&seen, false)
        });
        stroke(window, coasts, place, 1.0, rgb(COAST));

        let Some(orbit) = &self.orbit else { return };
        let ring: Vec<Seen> = orbit.ring.iter().map(see).collect();
        stroke(window, pieces(&ring, true), place, 1.5, rgba(ORBIT_BEHIND));
        stroke(window, pieces(&ring, false), place, 1.5, rgb(ORBIT));

        let object = see(&orbit.object);
        let dot = disc(place(object), px(OBJECT_RADIUS_PX), rgb(ORBIT));
        window.paint_quad(if object.behind {
            // A ring shows where the object is while the Earth hides it.
            quad(
                dot.bounds,
                px(OBJECT_RADIUS_PX),
                transparent_black(),
                px(1.5),
                rgb(ORBIT),
                BorderStyle::Solid,
            )
        } else {
            dot
        });
    }
}

/// The globe, filling the space it is given.
pub fn globe(globe: Globe) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                globe.paint(bounds, window);
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full()
}

fn disc(centre: Point<Pixels>, radius: Pixels, colour: gpui::Rgba) -> gpui::PaintQuad {
    let corner = point(centre.x - radius, centre.y - radius);
    fill(
        Bounds::new(corner, size(radius * 2.0, radius * 2.0)),
        colour,
    )
    .corner_radii(radius)
}

/// Draws lines as one path.
fn stroke(
    window: &mut Window,
    lines: impl IntoIterator<Item = Vec<Seen>>,
    place: impl Fn(Seen) -> Point<Pixels>,
    width: f32,
    colour: gpui::Rgba,
) {
    let mut path = PathBuilder::stroke(px(width));
    for line in lines {
        let mut points = line.into_iter().map(&place);
        if let Some(first) = points.next() {
            path.move_to(first);
            points.for_each(|next| path.line_to(next));
        }
    }
    // A path with no line in it does not build, and there is nothing to draw.
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

/// The distance from the centre of the Earth to the farthest thing drawn, in Earth radii.
fn extent(orbit: Option<&OrbitPath>) -> f64 {
    orbit
        .into_iter()
        .flat_map(|orbit| &orbit.ring)
        .map(|[x, y, z]| (x * x + y * y + z * z).sqrt())
        .fold(1.0, f64::max)
}

/// A point that is fixed to the Earth, after the Earth turns by `angle` radians.
fn turned([x, y, z]: [f64; 3], angle: f64) -> [f64; 3] {
    let (sin, cos) = angle.sin_cos();
    [x * cos - y * sin, x * sin + y * cos, z]
}

#[cfg(test)]
mod tests {
    use tracker_session::Duration;

    use super::*;

    fn assert_near(point: [f64; 3], expected: [f64; 3]) {
        for (got, want) in point.iter().zip(expected) {
            assert!((got - want).abs() < 1e-6, "{point:?} is not {expected:?}");
        }
    }

    fn orbit() -> CircularOrbit {
        CircularOrbit {
            // Three times the radius of the Earth.
            radius_km: 19_134.411,
            tilt_deg: 0.0,
            node_deg: 0.0,
            angle_deg: 0.0,
            epoch: Instant::from_datetime(2030, 1, 1, 0, 0, 0.0).unwrap(),
        }
    }

    #[test]
    fn the_coast_turns_eastwards_with_the_earth() {
        let quarter = std::f64::consts::FRAC_PI_2;

        assert_near(turned([1.0, 0.0, 0.5], quarter), [0.0, 1.0, 0.5]);
        let twelfth = std::f64::consts::FRAC_PI_6;
        assert_near(turned([0.0, 2.0, 0.0], twelfth), [-1.0, 3_f64.sqrt(), 0.0]);
    }

    #[test]
    fn a_drawn_orbit_is_in_earth_radii() {
        let orbit = orbit();
        let path = OrbitPath::of(&orbit, orbit.epoch);

        assert_near(path.object, [3.0, 0.0, 0.0]);
        assert_near(path.ring[0], [3.0, 0.0, 0.0]);
        assert_near(path.ring[path.ring.len() / 4], [0.0, 3.0, 0.0]);
    }

    #[test]
    fn the_object_moves_along_the_orbit() {
        let orbit = orbit();
        let later = orbit.epoch + Duration::from_seconds(600.0);
        let path = OrbitPath::of(&orbit, later);

        assert!(path.object[1] > 0.1, "{:?}", path.object);
    }

    #[test]
    fn the_faint_part_of_a_high_orbit_starts_at_the_edge_of_the_earth() {
        let orbit = CircularOrbit {
            radius_km: 42_164.0,
            ..orbit()
        };
        let path = OrbitPath::of(&orbit, orbit.epoch);
        let mut camera = Camera::default();
        // Level with the plane of the orbit, which is where a step of it looks longest.
        camera.drag(0.0, -20.0 / 0.35);

        let mut farthest: f64 = 0.0;
        // Many turns, so that the edge falls at many places along a step.
        for _ in 0..200 {
            camera.drag(0.1, 0.0);
            let ring: Vec<Seen> = path.ring.iter().map(|point| camera.see(*point)).collect();
            for seen in pieces(&ring, true).concat() {
                farthest = farthest.max(seen.right.hypot(seen.up));
            }
        }

        assert!(farthest > 0.9 && farthest < 1.05, "{farthest}");
    }

    #[test]
    fn the_drawing_reaches_to_the_orbit_or_else_to_the_surface() {
        let orbit = orbit();

        assert!((extent(Some(&OrbitPath::of(&orbit, orbit.epoch))) - 3.0).abs() < 1e-6);
        assert!((extent(None) - 1.0).abs() < 1e-9);
    }
}
