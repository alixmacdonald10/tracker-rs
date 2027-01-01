//! Time, coordinates, orbit fit and uncertainty. No file or network access.

mod fit;
mod frames;

use std::f64::consts::TAU;

pub use fit::{ALONG_ARCSEC, OrbitFit, fit};
pub use frames::{
    Sighting, angle_deg, direction, direction_to, of_date_to_j2000, site_km, teme_to_j2000,
};
pub use satkit::{Duration, Instant};

/// The equatorial radius of the Earth in km.
pub const EARTH_RADIUS_KM: f64 = 6_378.137;
const SPEED_OF_LIGHT_KM_S: f64 = 299_792.458;
/// The gravitational parameter of the Earth in km³/s².
const EARTH_MU: f64 = 398_600.441_8;
/// The Modified Julian Date of noon on 1 January 2000.
const J2000_MJD: f64 = 51_544.5;
/// The pieces of one turn of a drawn orbit. A piece that the Earth hides in part is drawn as
/// hidden, so long pieces make the orbit faint before it reaches the Earth.
pub const RING_STEPS: u32 = 1_440;

/// A circular orbit around the Earth. Its positions are in the frame that does not turn with
/// the Earth, from the equinox of the date as [`earth_angle`] counts: x is at that equinox and
/// z is north.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CircularOrbit {
    pub radius_km: f64,
    /// The angle between the orbit and the equator.
    pub tilt_deg: f64,
    /// The right ascension where the object crosses the equator northwards.
    pub node_deg: f64,
    /// The angle along the orbit from that crossing, at `epoch`.
    pub angle_deg: f64,
    pub epoch: Instant,
}

impl CircularOrbit {
    /// The position in km at `time`.
    #[must_use]
    pub fn position_km(&self, time: Instant) -> [f64; 3] {
        let seconds = (time - self.epoch).as_seconds();
        self.at(self.angle_deg.to_radians() + radians_per_s(self.radius_km) * seconds)
    }

    /// One turn of the orbit as points, from the position at `epoch` back to it.
    #[must_use]
    pub fn ring_km(&self) -> Vec<[f64; 3]> {
        let start = self.angle_deg.to_radians();
        (0..=RING_STEPS)
            .map(|step| self.at(start + TAU * f64::from(step) / f64::from(RING_STEPS)))
            .collect()
    }

    /// The position at `along` radians from the northward crossing of the equator.
    fn at(&self, along: f64) -> [f64; 3] {
        let (sin_along, cos_along) = along.sin_cos();
        let (sin_tilt, cos_tilt) = self.tilt_deg.to_radians().sin_cos();
        let (sin_node, cos_node) = self.node_deg.to_radians().sin_cos();
        [
            cos_node * cos_along - sin_node * sin_along * cos_tilt,
            sin_node * cos_along + cos_node * sin_along * cos_tilt,
            sin_along * sin_tilt,
        ]
        .map(|part| part * self.radius_km)
    }
}

/// How far a circular orbit of this radius turns in a second.
fn radians_per_s(radius_km: f64) -> f64 {
    (EARTH_MU / radius_km.powi(3)).sqrt()
}

/// The angle in radians from the mean equinox of the date to longitude 0 at `time`.
///
/// The angle does not start at right ascension 0 of J2000, which the image positions use.
/// The two were 0.35 degrees apart in 2027. `satkit::frametransform::qmod2gcrf` turns a
/// position from the first frame to the second.
///
/// It takes UTC as UT1, which is wrong by less than 0.004 degrees. `satkit` has the same
/// angle, but it reads and makes files for that small correction.
#[must_use]
pub fn earth_angle(time: Instant) -> f64 {
    let days = time.as_mjd_utc() - J2000_MJD;
    (280.460_618_37 + 360.985_647_366_29 * days)
        .rem_euclid(360.0)
        .to_radians()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rstest::rstest;

    use super::*;

    /// The radius of an orbit that turns once in one turn of the Earth.
    const HIGH_KM: f64 = 42_164.17;
    /// One turn of the Earth against the stars, in seconds.
    const SIDEREAL_DAY_S: f64 = 86_164.090_5;

    fn time(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Instant {
        Instant::from_datetime(year, month, day, hour, minute, 0.0).unwrap()
    }

    fn orbit(tilt_deg: f64, node_deg: f64, angle_deg: f64) -> CircularOrbit {
        CircularOrbit {
            radius_km: HIGH_KM,
            tilt_deg,
            node_deg,
            angle_deg,
            epoch: time(2030, 1, 1, 0, 0),
        }
    }

    fn assert_near(position: [f64; 3], expected: [f64; 3], within_km: f64) {
        for (got, want) in position.iter().zip(expected) {
            assert!(
                (got - want).abs() < within_km,
                "{position:?} is not {expected:?}"
            );
        }
    }

    // Each row has one angle that is not zero, or three that cannot be swapped.
    #[rstest]
    #[case::at_the_start(0.0, 0.0, 0.0, [HIGH_KM, 0.0, 0.0])]
    #[case::along_the_orbit(0.0, 0.0, 90.0, [0.0, HIGH_KM, 0.0])]
    #[case::node_turns_the_start(0.0, 90.0, 0.0, [0.0, HIGH_KM, 0.0])]
    #[case::tilt_lifts_the_orbit(90.0, 0.0, 90.0, [0.0, 0.0, HIGH_KM])]
    #[case::a_tilted_orbit_with_a_node(90.0, 90.0, 180.0, [0.0, -HIGH_KM, 0.0])]
    fn places_the_object_at_the_epoch(
        #[case] tilt: f64,
        #[case] node: f64,
        #[case] angle: f64,
        #[case] expected: [f64; 3],
    ) {
        let orbit = orbit(tilt, node, angle);

        assert_near(orbit.position_km(orbit.epoch), expected, 0.001);
    }

    #[rstest]
    #[case::a_quarter_turn_later(0.25, [0.0, HIGH_KM, 0.0])]
    #[case::a_full_turn_later(1.0, [HIGH_KM, 0.0, 0.0])]
    #[case::a_quarter_turn_before(-0.25, [0.0, -HIGH_KM, 0.0])]
    fn a_high_orbit_turns_once_a_sidereal_day(#[case] turns: f64, #[case] expected: [f64; 3]) {
        let orbit = orbit(0.0, 0.0, 0.0);
        let later = orbit.epoch + Duration::from_seconds(turns * SIDEREAL_DAY_S);

        assert_near(orbit.position_km(later), expected, 5.0);
    }

    #[test]
    fn the_drawn_orbit_is_one_closed_turn_through_the_object() {
        let orbit = orbit(10.0, 40.0, 30.0);
        let ring = orbit.ring_km();

        assert_near(ring[ring.len() - 1], ring[0], 0.001);
        assert_near(ring[ring.len() / 2], ring[0].map(|part| -part), 0.001);
        assert_near(orbit.position_km(orbit.epoch), ring[0], 0.001);
    }

    proptest! {
        #[test]
        fn the_object_stays_in_its_orbit(
            radius_km in 6_500.0..100_000.0_f64,
            tilt_deg in 0.0..180.0_f64,
            node_deg in 0.0..360.0_f64,
            angle_deg in 0.0..360.0_f64,
            seconds in -100_000.0..100_000.0_f64,
        ) {
            let orbit = CircularOrbit { radius_km, tilt_deg, node_deg, angle_deg, epoch: time(2030, 1, 1, 0, 0) };
            let [x, y, z] = orbit.position_km(orbit.epoch + Duration::from_seconds(seconds));
            let (sin_tilt, cos_tilt) = tilt_deg.to_radians().sin_cos();
            let (sin_node, cos_node) = node_deg.to_radians().sin_cos();
            // The distance from the plane of the orbit.
            let off_plane = x * sin_tilt * sin_node - y * sin_tilt * cos_node + z * cos_tilt;

            prop_assert!(((x * x + y * y + z * z).sqrt() - radius_km).abs() < 0.001);
            prop_assert!(off_plane.abs() < 0.001);
        }
    }

    // The second row is example 3-5 of Vallado, "Fundamentals of Astrodynamics".
    #[rstest]
    #[case::noon_2000(2000, 1, 1, 12, 0, 280.460_618)]
    #[case::vallado(1992, 8, 20, 12, 14, 152.578_788)]
    fn the_earth_angle_is_sidereal_time(
        #[case] year: i32,
        #[case] month: i32,
        #[case] day: i32,
        #[case] hour: i32,
        #[case] minute: i32,
        #[case] degrees: f64,
    ) {
        let angle = earth_angle(time(year, month, day, hour, minute)).to_degrees();

        assert!((angle - degrees).abs() < 0.001, "{angle}");
    }

    #[test]
    fn the_earth_turns_once_a_sidereal_day() {
        let start = time(2030, 1, 1, 0, 0);
        let later = start + Duration::from_seconds(SIDEREAL_DAY_S);

        assert!((earth_angle(later) - earth_angle(start)).abs() < 1e-4);
    }
}
