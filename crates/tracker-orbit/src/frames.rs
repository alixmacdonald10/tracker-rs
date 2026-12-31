//! Directions and positions in the frame of J2000, which plate solutions use.

use std::sync::Once;

use satkit::{
    earth_orientation_params::{self, EopRecord},
    frametransform,
    itrfcoord::ITRFCoord,
    mathtypes::Vector3,
};

use crate::{Instant, earth_angle};

/// One measured direction to an object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sighting {
    pub time: Instant,
    /// From the observer to the object, of length 1.
    pub direction: [f64; 3],
    /// Where the observer is, in km from the centre of the Earth.
    pub observer_km: [f64; 3],
}

/// The unit vector to a right ascension and a declination.
#[must_use]
pub fn direction(ra_deg: f64, dec_deg: f64) -> [f64; 3] {
    let (sin_ra, cos_ra) = ra_deg.to_radians().sin_cos();
    let (sin_dec, cos_dec) = dec_deg.to_radians().sin_cos();
    [cos_dec * cos_ra, cos_dec * sin_ra, sin_dec]
}

/// The unit vector from one place to another.
#[must_use]
pub fn direction_to(from_km: [f64; 3], to_km: [f64; 3]) -> [f64; 3] {
    let step = [0, 1, 2].map(|axis| to_km[axis] - from_km[axis]);
    let length = step[0].hypot(step[1]).hypot(step[2]);
    step.map(|part| part / length)
}

/// The angle between two directions, in degrees.
#[must_use]
pub fn angle_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let sine = cross[0].hypot(cross[1]).hypot(cross[2]);
    let cosine = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    sine.atan2(cosine).to_degrees()
}

/// Where a place on the Earth is at `time`, in km from the centre of the Earth.
#[must_use]
pub fn site_km(latitude_deg: f64, longitude_deg: f64, altitude_m: f64, time: Instant) -> [f64; 3] {
    let fixed = ITRFCoord::from_geodetic_deg(latitude_deg, longitude_deg, altitude_m).itrf;
    let (sin, cos) = earth_angle(time).sin_cos();
    // Turned with the Earth, from the equinox of the date.
    let of_date = Vector3::from_slice(&[
        fixed[0] * cos - fixed[1] * sin,
        fixed[0] * sin + fixed[1] * cos,
        fixed[2],
    ]);
    let turned = frametransform::qmod2gcrf(&time) * of_date;
    [0, 1, 2].map(|axis| turned[axis] / 1_000.0)
}

/// Turns a position from the frame that SGP4 gives (TEME) to the frame of J2000.
#[must_use]
pub fn teme_to_j2000(time: Instant, position_km: [f64; 3]) -> [f64; 3] {
    quieten_satkit();
    let turned = frametransform::qteme2gcrf(&time) * Vector3::from_slice(&position_km);
    [turned[0], turned[1], turned[2]]
}

/// Gives `satkit` a table of Earth data that holds no correction.
///
/// With no table, it makes a data folder, reads files and prints a warning that holds the time
/// it was asked for. The turn from TEME does not need the correction, because it cancels.
fn quieten_satkit() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        earth_orientation_params::disable_eop_time_warning();
        let none = EopRecord {
            mjd_utc: 0.0,
            dut1: 0.0,
            xp: 0.0,
            yp: 0.0,
            lod: 0.0,
            dx: 0.0,
            dy: 0.0,
            observed: true,
        };
        // `set_table` accepts one finite row at a valid date, so it cannot fail here.
        let _ = earth_orientation_params::set_table(&[none]);
    });
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rstest::rstest;

    use super::*;

    proptest! {
        #[test]
        fn two_points_of_one_meridian_are_apart_by_their_declinations(
            ra_deg in 0.0..360.0_f64,
            a in -90.0..90.0_f64,
            b in -90.0..90.0_f64,
        ) {
            let angle = angle_deg(direction(ra_deg, a), direction(ra_deg, b));

            prop_assert!((angle - (a - b).abs()).abs() < 1e-9, "{angle}");
        }
    }

    const EQUATOR_KM: f64 = 6_378.137;

    fn time(year: i32) -> Instant {
        Instant::from_datetime(year, 3, 1, 6, 30, 0.0).unwrap()
    }

    fn assert_near(got: [f64; 3], want: [f64; 3], within: f64) {
        for (got, want) in got.iter().zip(want) {
            assert!((got - want).abs() < within, "{got} is not {want}");
        }
    }

    #[rstest]
    #[case::start(0.0, 0.0, [1.0, 0.0, 0.0])]
    #[case::a_quarter_round(90.0, 0.0, [0.0, 1.0, 0.0])]
    #[case::north(123.0, 90.0, [0.0, 0.0, 1.0])]
    #[case::south_of_the_equator(180.0, -30.0, [-0.866_025_404, 0.0, -0.5])]
    fn points_at_a_place_on_the_sky(#[case] ra: f64, #[case] dec: f64, #[case] to: [f64; 3]) {
        assert_near(direction(ra, dec), to, 1e-8);
    }

    #[test]
    fn points_from_one_place_to_another() {
        let direction = direction_to([1.0, 2.0, 3.0], [4.0, -2.0, 3.0]);

        assert_near(direction, [0.6, -0.8, 0.0], 1e-12);
    }

    #[rstest]
    #[case::the_same([1.0, 0.0, 0.0], 0.0)]
    #[case::square([0.0, 0.0, 1.0], 90.0)]
    #[case::opposite([-1.0, 0.0, 0.0], 180.0)]
    fn measures_the_angle_between_directions(#[case] other: [f64; 3], #[case] degrees: f64) {
        assert!((angle_deg([1.0, 0.0, 0.0], other) - degrees).abs() < 1e-9);
    }

    #[test]
    fn measures_a_very_small_angle() {
        // A cosine alone loses an angle this small.
        let angle = angle_deg(direction(10.0, 0.0), direction(10.000_000_1, 0.0));

        assert!((angle - 1e-7).abs() < 1e-11, "{angle}");
    }

    #[test]
    fn a_site_turns_with_the_earth_from_the_equinox_of_the_date() {
        // In 2000 the equinox of the date is that of J2000.
        let noon = Instant::from_datetime(2000, 1, 1, 12, 0, 0.0).unwrap();
        let angle = earth_angle(noon);

        let site = site_km(0.0, 0.0, 0.0, noon);

        let expected = [EQUATOR_KM * angle.cos(), EQUATOR_KM * angle.sin(), 0.0];
        assert_near(site, expected, 0.1);
    }

    #[rstest]
    #[case(50.0, 10.0, 300.0)]
    #[case(-30.0, -70.0, 2_500.0)]
    fn a_site_agrees_with_the_longer_reduction_of_satkit(
        #[case] latitude: f64,
        #[case] longitude: f64,
        #[case] altitude: f64,
    ) {
        quieten_satkit();
        let time = time(2030);
        let fixed = ITRFCoord::from_geodetic_deg(latitude, longitude, altitude).itrf;
        let full = frametransform::qitrf2gcrf_approx(&time) * fixed;

        let site = site_km(latitude, longitude, altitude, time);

        // 30 years of precession move a site about 30 km. The terms that are left out here
        // are less than 1 km.
        assert_near(site, [0, 1, 2].map(|axis| full[axis] / 1_000.0), 1.0);
    }

    #[test]
    fn turns_a_position_from_the_frame_of_sgp4() {
        let time = time(2030);
        let position = [42_164.0, 0.0, 0.0];
        let date = Vector3::from_slice(&position);
        let precession_only = frametransform::qmod2gcrf(&time) * date;

        let turned = teme_to_j2000(time, position);

        // The two differ by the nutation alone, which is well under a minute of arc.
        let apart = angle_deg(
            turned.map(|part| part / 42_164.0),
            [0, 1, 2].map(|axis| precession_only[axis] / 42_164.0),
        );
        assert!(apart < 1.0 / 60.0 && apart > 0.001, "{apart}");
        // And the turn itself is some tenths of a degree.
        assert!(angle_deg(turned.map(|part| part / 42_164.0), [1.0, 0.0, 0.0]) > 0.3);
    }

    #[test]
    fn satkit_reads_no_earth_data_of_its_own() {
        let _ = teme_to_j2000(time(2030), [42_164.0, 0.0, 0.0]);

        // A table from a file would hold a correction that is not zero.
        let loaded = earth_orientation_params::get(&time(2020));
        assert_eq!(loaded, Some([0.0; 6]));
    }
}
