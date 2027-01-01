//! Draws the globe: the Earth, its coastlines, and orbits with the object on each.

use std::rc::Rc;

use gpui::{
    BorderStyle, Bounds, ContentMask, PathBuilder, Pixels, Point, Window, canvas, fill, point,
    prelude::*, px, quad, rgb, rgba, size, transparent_black,
};
use tracker_session::{CircularOrbit, EARTH_RADIUS_KM, Instant, Orbit};

use crate::camera::{Camera, Seen, pieces};

const OCEAN: u32 = 0x0017_2a3d;
const COAST: u32 = 0x006f_93ae;
/// The sample orbit.
pub const SAMPLE: u32 = 0x00e0_a458;
/// What comes from the catalogue: its orbit here, and its marks on the pictures.
pub const CATALOGUE: u32 = 0x00e0_7ad9;
/// Our fitted orbit.
pub const FITTED: u32 = 0x006c_e0a0;
/// How solid the part of an orbit is that the Earth hides, out of 255.
const BEHIND_ALPHA: u32 = 0x48;
const OBJECT_RADIUS_PX: f32 = 5.0;
/// The ring round our object. It leaves the dot of the catalogue in sight inside it.
const RING_RADIUS_PX: f32 = 9.0;
/// The lengths of a dash and of the gap after it.
const DASH_PX: [f32; 2] = [7.0, 5.0];

/// An orbit to draw, in Earth radii.
pub struct OrbitPath {
    pub ring: Vec<[f64; 3]>,
    pub object: [f64; 3],
    pub colour: u32,
    /// A dashed line with a ring for the object, so that an orbit under it stays in sight.
    dashed: bool,
}

impl OrbitPath {
    /// The whole sample orbit, and the place of the object on it at `time`.
    #[must_use]
    pub fn of(orbit: &CircularOrbit, time: Instant) -> Self {
        Self::from_km(orbit.ring_km(), orbit.position_km(time), SAMPLE)
    }

    // TODO: draw an uncertainty cloud.
    /// The whole of our fitted orbit, and the place of the object on it at `time`.
    #[must_use]
    pub fn fitted(orbit: &CircularOrbit, time: Instant) -> Self {
        Self {
            dashed: true,
            ..Self::from_km(orbit.ring_km(), orbit.position_km(time), FITTED)
        }
    }

    /// One turn of a catalogue orbit from `from`, and the place of the object at `time`.
    /// `None` when its elements give no orbit or no place.
    #[must_use]
    pub fn catalogue(orbit: &Orbit, from: Instant, time: Instant) -> Option<Self> {
        let ring = orbit.ring_km(from);
        if ring.is_empty() {
            return None;
        }
        Some(Self::from_km(ring, orbit.position_km(time)?, CATALOGUE))
    }

    fn from_km(ring: Vec<[f64; 3]>, object: [f64; 3], colour: u32) -> Self {
        let radii = |km: [f64; 3]| km.map(|part| part / EARTH_RADIUS_KM);
        Self {
            ring: ring.into_iter().map(radii).collect(),
            object: radii(object),
            colour,
            dashed: false,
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
    /// Drawn in this order, each over those before it.
    pub orbits: Vec<OrbitPath>,
}

impl Globe {
    #[allow(clippy::cast_possible_truncation)] // A screen place needs no more than `f32`.
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        let half_side = f32::from(bounds.size.width.min(bounds.size.height)) / 2.0;
        let scale = self
            .camera
            .pixels_per_radius(half_side.into(), extent(&self.orbits));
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
        stroke(window, coasts, place, (1.0, false), rgb(COAST));

        for orbit in &self.orbits {
            let ring: Vec<Seen> = orbit.ring.iter().map(see).collect();
            let faint = rgba((orbit.colour << 8) | BEHIND_ALPHA);
            let line = (if orbit.dashed { 2.0 } else { 1.5 }, orbit.dashed);
            stroke(window, pieces(&ring, true), place, line, faint);
            stroke(window, pieces(&ring, false), place, line, rgb(orbit.colour));

            let object = see(&orbit.object);
            let radius = if orbit.dashed {
                RING_RADIUS_PX
            } else {
                OBJECT_RADIUS_PX
            };
            let dot = disc(place(object), px(radius), rgb(orbit.colour));
            // A ring shows where the object is while the Earth hides it. Our object is always
            // a ring, so it gets faint then, as its orbit does.
            let edge = if orbit.dashed && object.behind {
                faint
            } else {
                rgb(orbit.colour)
            };
            window.paint_quad(if orbit.dashed || object.behind {
                quad(
                    dot.bounds,
                    px(radius),
                    transparent_black(),
                    px(1.5),
                    edge,
                    BorderStyle::Solid,
                )
            } else {
                dot
            });
        }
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

/// Draws lines as one path, of a width and dashed or not.
fn stroke(
    window: &mut Window,
    lines: impl IntoIterator<Item = Vec<Seen>>,
    place: impl Fn(Seen) -> Point<Pixels>,
    (width, dashed): (f32, bool),
    colour: gpui::Rgba,
) {
    let mut path = PathBuilder::stroke(px(width));
    if dashed {
        path = path.dash_array(&DASH_PX.map(px));
    }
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
fn extent(orbits: &[OrbitPath]) -> f64 {
    orbits
        .iter()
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
    use crate::made_up_elements::{stretched, three_lines};

    fn catalogue_orbit(turns_a_day: f64, eccentricity: f64) -> (Orbit, Instant) {
        let epoch = Instant::from_datetime(2030, 1, 1, 0, 0, 0.0).unwrap();
        let text = stretched(3, epoch, turns_a_day, 0.0, eccentricity);
        let orbit = tracker_catalogue::read(&text).remove(0).orbits.remove(0);
        (orbit, epoch)
    }

    #[test]
    fn draws_a_catalogue_orbit_in_its_own_colour_with_the_object_at_the_time() {
        let epoch = Instant::from_datetime(2030, 1, 1, 0, 0, 0.0).unwrap();
        let text = three_lines(3, epoch, 1.002_7, 0.0);
        let orbit = tracker_catalogue::read(&text).remove(0).orbits.remove(0);
        let later = epoch + Duration::from_seconds(6.0 * 3_600.0);

        let path = OrbitPath::catalogue(&orbit, epoch, later).unwrap();

        let km = |point: [f64; 3]| point.map(|part| part * EARTH_RADIUS_KM);
        let apart = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
        assert!(apart(km(path.ring[0]), orbit.position_km(epoch).unwrap()) < 0.001);
        assert!(apart(km(path.object), orbit.position_km(later).unwrap()) < 0.001);
        assert_eq!(path.colour, CATALOGUE);
        assert_ne!(OrbitPath::of(&self::orbit(), epoch).colour, CATALOGUE);
    }

    #[test]
    fn has_no_catalogue_orbit_where_the_elements_give_no_place() {
        // Low and long, so that it goes into the Earth.
        let (orbit, epoch) = catalogue_orbit(14.0, 0.5);

        assert!(OrbitPath::catalogue(&orbit, epoch, epoch).is_none());
    }

    #[test]
    fn draws_no_part_of_an_orbit_that_goes_into_the_earth() {
        let epoch = Instant::from_datetime(2030, 1, 1, 0, 0, 0.0).unwrap();
        // At its far end it has a place, though not for the whole turn.
        let text = stretched(3, epoch, 14.0, 180.0, 0.5);
        let orbit = tracker_catalogue::read(&text).remove(0).orbits.remove(0);
        assert!(orbit.position_km(epoch).is_some());

        assert!(OrbitPath::catalogue(&orbit, epoch, epoch).is_none());
    }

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

        let farther = CircularOrbit {
            radius_km: 2.0 * orbit.radius_km,
            ..orbit
        };
        let path = |orbit| OrbitPath::of(&orbit, orbit.epoch);

        assert!((extent(&[path(orbit)]) - 3.0).abs() < 1e-6);
        assert!((extent(&[path(orbit), path(farther)]) - 6.0).abs() < 1e-6);
        assert!((extent(&[path(farther), path(orbit)]) - 6.0).abs() < 1e-6);
        assert!((extent(&[]) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn draws_our_orbit_dashed_in_its_own_colour() {
        let orbit = orbit();
        let later = orbit.epoch + Duration::from_seconds(600.0);

        let path = OrbitPath::fitted(&orbit, later);

        assert_eq!((path.colour, path.dashed), (FITTED, true));
        assert!(!OrbitPath::of(&orbit, later).dashed);
        assert_near(path.object, OrbitPath::of(&orbit, later).object);
        assert_near(path.ring[path.ring.len() / 4], [0.0, 3.0, 0.0]);
    }
}
