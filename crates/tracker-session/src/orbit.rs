//! The orbit that this project works out from the streaks of a group, and how far it is from
//! the catalogue orbit.

use tracker_catalogue::Orbit;
use tracker_orbit::{
    CircularOrbit, Instant, OrbitFit, angle_deg, direction_to, fit, of_date_to_j2000,
};

use crate::{
    Analysis, Shot,
    identify::{observer, sightings},
};

/// The circular orbits that explain the streaks of `analysis`, the best first. Empty when there
/// are too few ends of streaks on the images, or no circle passes near them.
#[must_use]
pub fn fit_orbits(analysis: &Analysis) -> Vec<OrbitFit> {
    fit(&sightings(analysis))
}

/// How far apart the fitted orbit and the catalogue orbit look from the telescope of `shot` at
/// `time`, in degrees. `None` when the catalogue elements give no position then.
#[must_use]
pub fn apart_deg(
    shot: &Shot,
    fitted: &CircularOrbit,
    catalogue: &Orbit,
    time: Instant,
) -> Option<f64> {
    let observer = observer(shot, time);
    let theirs = *catalogue.seen_from(&[(time, observer)])?.first()?;
    let place = of_date_to_j2000(time, fitted.position_km(time));
    Some(angle_deg(direction_to(observer, place), theirs))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_catalogue::read;
    use tracker_orbit::{Duration, angle_deg, direction_to, of_date_to_j2000, site_km};

    use super::*;
    use crate::{
        identify::tests::{analysis, orbit, time},
        made_up_elements::stretched,
    };

    fn shot() -> Shot {
        analysis().images[0].shot.clone().unwrap()
    }

    /// Where the telescope of the made-up header is.
    fn site(time: Instant) -> [f64; 3] {
        site_km(10.5, 20.25, 300.0, time)
    }

    #[test]
    fn fits_the_orbit_of_the_streaks() {
        let orbits = fit_orbits(&analysis());

        assert_eq!(orbits.len(), 1, "{orbits:?}");
        let found = orbits[0];
        let place = orbit(3, 100.0).position_km(time(0)).unwrap();
        let [x, y, z] = of_date_to_j2000(time(0), place);
        let [east, north, up] = site(time(0));
        let distance = (x - east).hypot(y - north).hypot(z - up);
        assert!(
            (found.distance_km - distance).abs() < 50.0,
            "{found:?} {distance}"
        );
        // The made-up elements have a tilt of 10 degrees.
        assert!((found.orbit.tilt_deg - 10.0).abs() < 0.2, "{found:?}");
        assert_eq!(found.orbit.epoch, time(0));
    }

    #[test]
    fn has_no_orbit_without_streaks() {
        let mut analysis = analysis();
        for image in &mut analysis.images {
            image.streak = None;
        }

        assert_eq!(fit_orbits(&analysis), []);
    }

    #[test]
    fn the_fitted_orbit_of_the_streaks_looks_to_be_where_the_catalogue_has_it() {
        let found = fit_orbits(&analysis())[0];

        let apart = apart_deg(&shot(), &found.orbit, &orbit(3, 100.0), time(30)).unwrap();

        assert!(apart < 0.01, "{apart}");
    }

    // Six hours on, the Earth has turned a quarter round, so the place of the telescope counts.
    #[rstest]
    #[case::at_the_images(0.0)]
    #[case::six_hours_on(21_600.0)]
    fn is_the_angle_between_the_two_as_the_telescope_sees_them_then(#[case] after: f64) {
        let fitted = fit_orbits(&analysis())[0].orbit;
        // Moved on along its own orbit, so that the two are clearly apart.
        let moved = CircularOrbit {
            angle_deg: fitted.angle_deg + 5.0,
            ..fitted
        };
        let catalogue = orbit(3, 100.0);
        let at = time(0) + Duration::from_seconds(after);

        let apart = apart_deg(&shot(), &moved, &catalogue, at).unwrap();

        let ours = direction_to(site(at), of_date_to_j2000(at, moved.position_km(at)));
        let theirs = catalogue.seen_from(&[(at, site(at))]).unwrap()[0];
        assert!((apart - angle_deg(ours, theirs)).abs() < 1e-9, "{apart}");
        assert!(apart > 4.0, "{apart}");
    }

    #[test]
    fn says_nothing_where_the_catalogue_has_no_place() {
        // Low and long, so that it goes into the Earth.
        let text = stretched(3, time(0), 14.0, 0.0, 0.5);
        let lost = read(&text).remove(0).orbits.remove(0);
        let fitted = fit_orbits(&analysis())[0].orbit;

        assert_eq!(apart_deg(&shot(), &fitted, &lost, time(0)), None);
    }
}
