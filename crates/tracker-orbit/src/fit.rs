//! Fits a circular orbit to the sightings of one object.

use nalgebra::{DVector, Matrix3, MatrixXx4, Rotation3, Vector3, Vector4};

use crate::{
    CircularOrbit, Instant, SPEED_OF_LIGHT_KM_S, Sighting, angle_deg,
    frames::{from_plate_solution, j2000_to_of_date},
    radians_per_s,
};

const ARCSEC: f64 = std::f64::consts::PI / 180.0 / 3_600.0;
/// The expected error of a sighting along the motion of the object and across it, in
/// arcseconds. The end of a streak is much less exact along the streak than across it.
const ALONG_ARCSEC: f64 = 2.0;
const ACROSS_ARCSEC: f64 = 0.5;
/// A circle that is farther than this from the sightings on average (the root of the mean
/// square), in arcseconds, does not explain them.
const MOST_MISS_ARCSEC: f64 = 30.0;
/// How much more than the best one another circle can cost and still be listed: the chi-squared
/// value that a circle of 4 parts stays under 95 times in 100.
const MOST_WORSE: f64 = 9.49;
/// The radii that are searched, in km. The least is just above the air.
const RADII_KM: [f64; 2] = [6_500.0, 500_000.0];
const RADIUS_STEPS: u32 = 400;
const FIT_STEPS: usize = 100;
/// The small changes that give the slopes: of the radius in km, and of three turns in radians.
const NUDGES: [f64; 4] = [0.01, 1e-7, 1e-7, 1e-7];

/// An orbit that explains the sightings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitFit {
    pub orbit: CircularOrbit,
    /// From the observer to the object at the first sighting.
    pub distance_km: f64,
    /// One standard error of the distance, from the error of the sightings alone. It does not
    /// cover the orbit being stretched and not a circle.
    pub plus_or_minus_km: f64,
}

/// A sighting in the frame of the equinox of the date, ready to compare with a circle.
struct Ray {
    /// After the epoch.
    seconds: f64,
    direction: Vector3<f64>,
    observer_km: Vector3<f64>,
    /// Square to the direction: the way of the motion, and across it.
    along: Vector3<f64>,
    across: Vector3<f64>,
}

impl Ray {
    /// Where the line of sight leaves a sphere of this radius about the centre of the Earth.
    fn on_sphere(&self, radius_km: f64) -> Vector3<f64> {
        let back = self.observer_km.dot(&self.direction);
        let inside = radius_km.powi(2) - self.observer_km.norm_squared();
        self.observer_km + self.direction * ((back * back + inside).sqrt() - back)
    }
}

/// A circular orbit in the form that the fit changes.
#[derive(Clone, Copy)]
struct Circle {
    radius_km: f64,
    /// The columns are the place at the epoch, the way of motion there and the normal.
    frame: Matrix3<f64>,
}

impl Circle {
    /// The circle through the places where two lines of sight leave the sphere of this radius.
    /// The epoch is the time of `first`.
    fn through(first: &Ray, last: &Ray, radius_km: f64) -> Self {
        let (from, to) = (first.on_sphere(radius_km), last.on_sphere(radius_km));
        let normal = from.cross(&to).normalize();
        let place = from.normalize();
        Self {
            radius_km,
            frame: Matrix3::from_columns(&[place, normal.cross(&place), normal]),
        }
    }

    fn place_km(&self, seconds: f64) -> Vector3<f64> {
        let (sin, cos) = (radians_per_s(self.radius_km) * seconds).sin_cos();
        (self.frame.column(0) * cos + self.frame.column(1) * sin) * self.radius_km
    }

    fn distance_km(&self, ray: &Ray) -> f64 {
        (self.place_km(ray.seconds) - ray.observer_km).norm()
    }

    /// This circle with its radius changed and its frame turned.
    fn stepped(&self, step: Vector4<f64>) -> Self {
        let turn = Rotation3::new(Vector3::new(step[1], step[2], step[3]));
        Self {
            radius_km: self.radius_km + step[0],
            frame: turn.matrix() * self.frame,
        }
    }

    /// How far the circle is from each ray, along and across, in expected errors.
    fn misses(&self, rays: &[Ray]) -> DVector<f64> {
        let both = rays.iter().flat_map(|ray| {
            // Light leaves the object before it arrives.
            let delay = self.distance_km(ray) / SPEED_OF_LIGHT_KM_S;
            let towards = (self.place_km(ray.seconds - delay) - ray.observer_km).normalize();
            let [along, across] = [ray.along, ray.across].map(|side| side.dot(&towards));
            // The whole angle, so that a place behind the observer is far from the sighting.
            let sine = along.hypot(across).max(1e-15);
            let scale = sine.atan2(ray.direction.dot(&towards)) / sine / ARCSEC;
            [along * scale / ALONG_ARCSEC, across * scale / ACROSS_ARCSEC]
        });
        DVector::from_iterator(2 * rays.len(), both)
    }

    /// How each miss changes with the radius and with each turn.
    fn slopes(&self, rays: &[Ray]) -> MatrixXx4<f64> {
        let mut slopes = MatrixXx4::zeros(2 * rays.len());
        for (part, nudge) in NUDGES.into_iter().enumerate() {
            let [up, down] = [nudge, -nudge].map(|by| {
                let moved = self.stepped(Vector4::ith(part, by));
                moved.misses(rays)
            });
            slopes.set_column(part, &((up - down) / (2.0 * nudge)));
        }
        slopes
    }

    /// The nearest circle that Levenberg-Marquardt steps reach from this one, and the sum of
    /// the squares of its misses.
    fn fitted(mut self, rays: &[Ray]) -> (Self, f64) {
        let mut misses = self.misses(rays);
        let mut cost = misses.norm_squared();
        let mut damping = 1e-3;
        for _ in 0..FIT_STEPS {
            let slopes = self.slopes(rays);
            let mut matrix = slopes.tr_mul(&slopes);
            let downhill = -slopes.tr_mul(&misses);
            for part in 0..4 {
                matrix[(part, part)] *= 1.0 + damping;
            }
            let Some(matrix) = matrix.cholesky() else {
                damping *= 10.0;
                continue;
            };
            let next =
                self.stepped(matrix.solve(&Vector4::from_iterator(downhill.iter().copied())));
            let next_misses = next.misses(rays);
            let next_cost = next_misses.norm_squared();
            if next_cost < cost {
                (self, misses, cost) = (next, next_misses, next_cost);
                damping /= 10.0;
            } else {
                damping *= 10.0;
            }
        }
        (self, cost)
    }

    /// The root of the mean square of the angles between the rays and the circle.
    fn miss_arcsec(&self, rays: &[Ray]) -> f64 {
        let misses = self.misses(rays);
        let sizes = [ALONG_ARCSEC, ACROSS_ARCSEC].into_iter().cycle();
        let squares: f64 = misses
            .iter()
            .zip(sizes)
            .map(|(miss, size)| (miss * size).powi(2))
            .sum();
        (squares / count(rays.len())).sqrt()
    }

    /// One standard error of the distance to the first ray. The expected errors count in full,
    /// and more when the circle misses by more than they allow. `None` when the rays leave a
    /// part of the circle free.
    fn plus_or_minus_km(&self, rays: &[Ray], cost: f64) -> Option<f64> {
        let slopes = self.slopes(rays);
        let gradient = Vector4::from_fn(|part, _| {
            let nudge = NUDGES[part];
            let [up, down] = [nudge, -nudge].map(|by| {
                let moved = self.stepped(Vector4::ith(part, by));
                moved.distance_km(&rays[0])
            });
            (up - down) / (2.0 * nudge)
        });
        let matrix = slopes.tr_mul(&slopes).cholesky()?;
        let variance = gradient.dot(&matrix.solve(&gradient));
        Some(variance.sqrt() * (cost / freedom(rays)).sqrt().max(1.0))
    }

    fn orbit(&self, epoch: Instant) -> CircularOrbit {
        let [place, normal] = [0, 2].map(|column| self.frame.column(column).into_owned());
        // Where the orbit crosses the equator northwards. An orbit over the equator has no
        // such place, and any start on it serves.
        let node = normal.x.atan2(-normal.y);
        let crossing = Vector3::new(node.cos(), node.sin(), 0.0);
        let along = place
            .dot(&normal.cross(&crossing))
            .atan2(place.dot(&crossing));
        CircularOrbit {
            radius_km: self.radius_km,
            tilt_deg: normal.x.hypot(normal.y).atan2(normal.z).to_degrees(),
            node_deg: node.to_degrees().rem_euclid(360.0),
            angle_deg: along.to_degrees().rem_euclid(360.0),
            epoch,
        }
    }

    /// Whether two fits reached the same circle. The places where the sightings leave a sphere
    /// fix a circle, so two circles that explain the same sightings differ in radius.
    fn is_same_as(&self, other: &Self) -> bool {
        (self.radius_km / other.radius_km - 1.0).abs() < 0.01
    }
}

/// Whether a circle of this cost explains the sightings about as well as the best one.
/// `freedom` is the number of misses that the circle cannot fit away.
fn about_as_good(cost: f64, best: f64, freedom: f64) -> bool {
    // A best circle that misses by more than expected makes each miss count for less.
    cost - best <= MOST_WORSE * (best / freedom).max(1.0)
}

/// The circular orbits that explain `sightings`, the best first. Empty when there are fewer
/// than three sightings, all are at one time, or no circle passes near them.
#[must_use]
pub fn fit(sightings: &[Sighting]) -> Vec<OrbitFit> {
    // Two sightings fix a circle with nothing left over to say how good it is.
    if sightings.len() < 3 {
        return Vec::new();
    }
    let mut sightings = sightings.to_vec();
    sightings.sort_by_key(|sighting| sighting.time);
    let epoch = sightings[0].time;
    // With all of them at one time, no radius turns far enough, and there is no start.
    let rays = rays(&sightings);

    let mut circles: Vec<(Circle, f64)> = starts(&rays)
        .into_iter()
        .map(|start| start.fitted(&rays))
        // A miss that is not a number fails this test too.
        .filter(|(circle, _)| circle.miss_arcsec(&rays) <= MOST_MISS_ARCSEC)
        .collect();
    circles.sort_by(|a, b| a.1.total_cmp(&b.1));
    circles.dedup_by(|next, kept| kept.0.is_same_as(&next.0));
    if let Some(&(_, best)) = circles.first() {
        circles.retain(|&(_, cost)| about_as_good(cost, best, freedom(&rays)));
    }

    circles
        .into_iter()
        .filter_map(|(circle, cost)| {
            Some(OrbitFit {
                orbit: circle.orbit(epoch),
                distance_km: circle.distance_km(&rays[0]),
                plus_or_minus_km: circle.plus_or_minus_km(&rays, cost)?,
            })
        })
        .collect()
}

/// The sightings, in time order, as the fit reads them. The epoch is the time of the first.
fn rays(sightings: &[Sighting]) -> Vec<Ray> {
    let epoch = sightings[0].time;
    // The whole fit is in the frame of the equinox of the date, which `earth_angle` counts
    // from, so that the orbit can be drawn on the globe as it is.
    let turn = |position| Vector3::from(j2000_to_of_date(epoch, position));
    let direction =
        |sighting: &Sighting| turn(from_plate_solution(sighting.direction, sighting.time));
    let motion = direction(&sightings[sightings.len() - 1]) - direction(&sightings[0]);
    sightings
        .iter()
        .map(|sighting| {
            let towards = direction(sighting);
            let along = (motion - towards * towards.dot(&motion)).normalize();
            Ray {
                seconds: (sighting.time - epoch).as_seconds(),
                direction: towards,
                observer_km: turn(sighting.observer_km),
                along,
                across: towards.cross(&along),
            }
        })
        .collect()
}

/// A circle for each radius at which the first and the last ray are as far apart as the circle
/// turns in the time between them. The fit starts from each.
fn starts(rays: &[Ray]) -> Vec<Circle> {
    let (first, last) = (&rays[0], &rays[rays.len() - 1]);
    let time_between = last.seconds - first.seconds;
    let too_far = |radius_km: f64| {
        let [from, to] = [first, last].map(|ray| ray.on_sphere(radius_km).into());
        angle_deg(from, to).to_radians() - radians_per_s(radius_km) * time_between
    };
    let [low, high] = RADII_KM;
    // Each step is the same part farther out than the one before it.
    let radius = |step: u32| low * (high / low).powf(f64::from(step) / f64::from(RADIUS_STEPS));
    (0..RADIUS_STEPS)
        .filter(|&step| too_far(radius(step)) * too_far(radius(step + 1)) <= 0.0)
        .map(|step| Circle::through(first, last, radius(step)))
        .collect()
}

/// The number of misses that a circle cannot fit away: each ray gives 2, and the circle has 4
/// parts to fit to them.
fn freedom(rays: &[Ray]) -> f64 {
    count(2 * rays.len() - 4)
}

#[allow(clippy::cast_precision_loss)] // A few sightings.
fn count(number: usize) -> f64 {
    number as f64
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::{
        Duration, Instant, SPEED_OF_LIGHT_KM_S, angle_deg, direction_to,
        frames::from_plate_solution, of_date_to_j2000, site_km,
    };

    /// The radius of an orbit that turns once in one turn of the Earth.
    const HIGH_KM: f64 = 42_164.17;
    const ARCSEC: f64 = std::f64::consts::PI / 180.0 / 3_600.0;
    /// The start and the end of three exposures of 10 s with 20 s between them.
    const THREE_IMAGES: [f64; 6] = [0.0, 10.0, 30.0, 40.0, 60.0, 70.0];

    /// Random numbers that are the same on every run.
    struct Random(u64);

    impl Random {
        /// From 0 to 1.
        fn unit(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            #[allow(clippy::cast_precision_loss)] // 53 bits fit.
            let part = (self.0 >> 11) as f64 / (1_u64 << 53) as f64;
            part
        }

        fn between(&mut self, low: f64, high: f64) -> f64 {
            low + (high - low) * self.unit()
        }

        /// With a mean of 0 and a standard deviation of 1.
        fn normal(&mut self) -> f64 {
            let size = (-2.0 * self.unit().max(1e-300).ln()).sqrt();
            size * (std::f64::consts::TAU * self.unit()).cos()
        }
    }

    fn epoch() -> Instant {
        Instant::from_datetime(2030, 3, 1, 6, 30, 0.0).unwrap()
    }

    fn orbit(radius_km: f64, tilt_deg: f64, node_deg: f64, angle_deg: f64) -> CircularOrbit {
        CircularOrbit {
            radius_km,
            tilt_deg,
            node_deg,
            angle_deg,
            epoch: epoch(),
        }
    }

    fn length([x, y, z]: [f64; 3]) -> f64 {
        x.hypot(y).hypot(z)
    }

    fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
        length([a[0] - b[0], a[1] - b[1], a[2] - b[2]])
    }

    fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn unit(v: [f64; 3]) -> [f64; 3] {
        v.map(|part| part / length(v))
    }

    /// The site from which `orbit` is high in the sky at its epoch.
    fn site_below(orbit: &CircularOrbit) -> [f64; 2] {
        let [x, y, z] = orbit.position_km(orbit.epoch);
        let longitude = y.atan2(x) - crate::earth_angle(orbit.epoch);
        let latitude = z.atan2(x.hypot(y)).to_degrees();
        [latitude * 0.7 + 5.0, longitude.to_degrees() + 12.0]
    }

    /// `orbit` as a plate solution of each time has it, from a site on the Earth.
    fn sight(
        orbit: &CircularOrbit,
        [latitude, longitude]: [f64; 2],
        seconds: &[f64],
    ) -> Vec<Sighting> {
        seconds
            .iter()
            .map(|&after| {
                let time = orbit.epoch + Duration::from_seconds(after);
                let observer_km = site_km(latitude, longitude, 500.0, time);
                let mut delay = 0.0;
                let mut position = [0.0; 3];
                // Light leaves the object before it arrives.
                for _ in 0..3 {
                    let left = time - Duration::from_seconds(delay);
                    position = of_date_to_j2000(orbit.epoch, orbit.position_km(left));
                    delay = apart(position, observer_km) / SPEED_OF_LIGHT_KM_S;
                }
                let true_direction = direction_to(observer_km, position);
                let seen = from_plate_solution(true_direction, time);
                // The other way round: a plate solution leaves the aberration out.
                let plate = unit([0, 1, 2].map(|axis| 2.0 * true_direction[axis] - seen[axis]));
                Sighting {
                    time,
                    direction: plate,
                    observer_km,
                }
            })
            .collect()
    }

    /// Moves the direction of `sighting` by these arcseconds along the motion and across it.
    fn nudge(sighting: &mut Sighting, motion: [f64; 3], along: f64, across: f64) {
        let direction = sighting.direction;
        let ahead = unit(cross(cross(direction, motion), direction));
        let side = cross(direction, ahead);
        sighting.direction =
            unit([0, 1, 2].map(|axis| {
                direction[axis] + (along * ahead[axis] + across * side[axis]) * ARCSEC
            }));
    }

    fn motion(sightings: &[Sighting]) -> [f64; 3] {
        let (first, last) = (
            sightings[0].direction,
            sightings[sightings.len() - 1].direction,
        );
        [0, 1, 2].map(|axis| last[axis] - first[axis])
    }

    /// The sightings of three images with the middle one moved across the motion.
    fn with_the_middle_image_aside(arcsec: f64) -> Vec<Sighting> {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let mut sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
        let motion = motion(&sightings);
        for sighting in &mut sightings[2..4] {
            nudge(sighting, motion, 0.0, arcsec);
        }
        sightings
    }

    fn assert_is_orbit(found: &OrbitFit, truth: &CircularOrbit, sightings: &[Sighting]) {
        assert!(
            (found.orbit.radius_km - truth.radius_km).abs() < 0.01,
            "{found:?}"
        );
        assert!(
            (found.orbit.tilt_deg - truth.tilt_deg).abs() < 1e-3,
            "{found:?}"
        );
        // The places say the same as the other angles, also where the node has no meaning.
        for after in [0.0, 70.0, 3_600.0] {
            let time = truth.epoch + Duration::from_seconds(after);
            let off = apart(found.orbit.position_km(time), truth.position_km(time));
            assert!(off < 0.1, "{off} km after {after} s: {found:?}");
        }
        let first = sightings
            .iter()
            .min_by_key(|sighting| sighting.time)
            .unwrap();
        let place = of_date_to_j2000(truth.epoch, truth.position_km(truth.epoch));
        let distance = apart(place, first.observer_km);
        assert!(
            (found.distance_km - distance).abs() < 0.01,
            "{found:?} not {distance}"
        );
    }

    #[rstest]
    #[case::high(orbit(HIGH_KM, 10.0, 40.0, 30.0))]
    #[case::flat_over_the_equator(orbit(HIGH_KM, 0.0, 0.0, 100.0))]
    #[case::nearly_flat(orbit(HIGH_KM, 0.05, 250.0, 10.0))]
    #[case::medium(orbit(26_560.0, 55.0, 200.0, 300.0))]
    #[case::backwards(orbit(30_000.0, 140.0, 355.0, 200.0))]
    #[case::low(orbit(8_000.0, 70.0, 120.0, 5.0))]
    fn finds_the_orbit_of_its_sightings(#[case] truth: CircularOrbit) {
        let sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);

        let found = fit(&sightings);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_is_orbit(&found[0], &truth, &sightings);
    }

    /// The start and the end of three exposures of 1 s in 10 s.
    const TEN_SECONDS: [f64; 6] = [0.0, 1.0, 4.5, 5.5, 9.0, 10.0];

    // For a short time, two low orbits can look nearly the same from one site.
    #[test]
    fn lists_each_circle_that_fits_about_as_well_the_best_first() {
        let truth = orbit(7_071.418, 116.413, 87.869, 335.316);
        let sightings = sight(&truth, [-69.781, -105.857], &TEN_SECONDS);

        let found = fit(&sightings);

        assert_eq!(found.len(), 2, "{found:?}");
        assert_is_orbit(&found[0], &truth, &sightings);
        assert!(
            (found[1].orbit.radius_km - 6_661.0).abs() < 50.0,
            "{found:?}"
        );
    }

    // A second circle misses these by less than the limit, but far more than the first does.
    #[test]
    fn leaves_out_a_circle_that_fits_much_worse() {
        let truth = orbit(7_755.509, 0.623, 71.915, 199.329);
        let sightings = sight(&truth, [4.141, -34.327], &[0.0, 30.0, 60.0]);
        assert_eq!(starts(&rays(&sightings)).len(), 2);

        let found = fit(&sightings);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_is_orbit(&found[0], &truth, &sightings);
    }

    // The 4 parts of a circle put 95 of 100 true ones within 9.49 of the least cost.
    #[rstest]
    #[case::within(9.4, 0.0, true)]
    #[case::past(9.6, 0.0, false)]
    // The best one misses by twice what is expected of 8, so the room is twice as wide.
    #[case::within_a_bad_best(34.9, 16.0, true)]
    #[case::past_a_bad_best(35.1, 16.0, false)]
    // A best one that misses by less than is expected does not narrow the room.
    #[case::within_a_good_best(9.9, 0.5, true)]
    #[case::past_a_good_best(10.1, 0.5, false)]
    fn knows_a_circle_that_fits_about_as_well(
        #[case] cost: f64,
        #[case] best: f64,
        #[case] as_well: bool,
    ) {
        assert_eq!(about_as_good(cost, best, 8.0), as_well);
    }

    #[test]
    fn a_circle_that_two_starts_reach_is_listed_once() {
        let truth = orbit(7_087.965, 60.656, 38.622, 22.834);
        let sightings = sight(&truth, [60.142, -172.789], &[0.0, 150.0, 300.0]);
        assert_eq!(starts(&rays(&sightings)).len(), 2);

        let found = fit(&sightings);

        assert_eq!(found.len(), 1, "{found:?}");
        assert_is_orbit(&found[0], &truth, &sightings);
    }

    #[test]
    fn a_circle_behind_the_observer_is_far_from_the_sightings() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
        let ahead = rays(&sightings);
        let circle = Circle::through(&ahead[0], &ahead[5], HIGH_KM);
        let mut turned_round = sightings.clone();
        for sighting in &mut turned_round {
            sighting.direction = sighting.direction.map(|part| -part);
        }

        assert!(circle.miss_arcsec(&ahead) < 60.0);
        // Half a turn is 648 000 arcseconds.
        assert!(circle.miss_arcsec(&rays(&turned_round)) > 600_000.0);
    }

    #[test]
    fn three_sightings_are_enough() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let sightings = sight(&truth, site_below(&truth), &[0.0, 30.0, 70.0]);

        let found = fit(&sightings);

        assert_is_orbit(&found[0], &truth, &sightings);
    }

    #[test]
    fn the_order_of_the_sightings_does_not_matter() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
        let mut shuffled = sightings.clone();
        shuffled.reverse();
        shuffled.swap(1, 4);

        assert_eq!(fit(&shuffled), fit(&sightings));
    }

    #[rstest]
    #[case::none(&[])]
    #[case::one(&[0.0])]
    #[case::two(&[0.0, 70.0])]
    #[case::all_at_one_time(&[5.0, 5.0, 5.0])]
    fn there_is_no_orbit_with_too_little_to_go_on(#[case] seconds: &[f64]) {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let sightings = sight(&truth, site_below(&truth), seconds);

        assert_eq!(fit(&sightings), []);
    }

    #[rstest]
    #[case::the_first(0)]
    #[case::one_in_between(2)]
    #[case::the_last(5)]
    fn there_is_no_orbit_with_a_direction_that_is_not_a_number(#[case] which: usize) {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let mut sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
        sightings[which].direction[1] = f64::NAN;

        assert_eq!(fit(&sightings), []);
    }

    // The middle image aside by 1 leaves a circle 0.47 away from the sightings on average.
    #[rstest]
    #[case::within_the_limit(55.0, true)]
    #[case::past_the_limit(75.0, false)]
    fn a_circle_that_misses_by_too_much_is_no_orbit(#[case] aside: f64, #[case] found: bool) {
        let fits = fit(&with_the_middle_image_aside(aside));

        assert_eq!(!fits.is_empty(), found, "{fits:?}");
    }

    #[test]
    fn exact_sightings_still_carry_the_expected_error() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);

        let found = fit(&sight(&truth, site_below(&truth), &THREE_IMAGES));

        let sure = found[0].plus_or_minus_km;
        assert!(sure > 5.0 && sure < 500.0, "{sure}");
    }

    // Six rays give 12 misses for the 4 parts of a circle, so the expected errors alone give a
    // cost of about 8.
    #[test]
    fn the_plus_or_minus_grows_with_the_misses_but_never_shrinks_below_the_expected() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
        let rays = rays(&sightings);
        let circle = Circle::through(&rays[0], &rays[5], HIGH_KM);
        let sure = |cost| circle.plus_or_minus_km(&rays, cost).unwrap();

        assert!((sure(32.0) / sure(8.0) - 2.0).abs() < 1e-9);
        assert!((sure(2.0) / sure(8.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn sightings_that_fit_badly_are_less_sure() {
        let exact = fit(&with_the_middle_image_aside(0.0));
        let bent = fit(&with_the_middle_image_aside(20.0));

        let grown = bent[0].plus_or_minus_km / exact[0].plus_or_minus_km;
        assert!(grown > 5.0, "{grown}");
    }

    // The end of a streak is less exact along the streak than across it. The made-up errors
    // here are the expected ones: 2 arcseconds along and 0.5 across.
    #[test]
    fn the_true_distance_is_within_twice_the_plus_or_minus_about_95_times_in_100() {
        const RUNS: u32 = 600;
        let mut random = Random(4_242);
        let mut inside = 0;
        for _ in 0..RUNS {
            let truth = orbit(
                random.between(20_000.0, 50_000.0),
                random.between(0.0, 70.0),
                random.between(0.0, 360.0),
                random.between(0.0, 360.0),
            );
            let mut sightings = sight(&truth, site_below(&truth), &THREE_IMAGES);
            let place = of_date_to_j2000(truth.epoch, truth.position_km(truth.epoch));
            let distance = apart(place, sightings[0].observer_km);
            let motion = motion(&sightings);
            for sighting in &mut sightings {
                nudge(
                    sighting,
                    motion,
                    2.0 * random.normal(),
                    0.5 * random.normal(),
                );
            }

            let found = fit(&sightings)[0];

            inside +=
                u32::from((found.distance_km - distance).abs() <= 2.0 * found.plus_or_minus_km);
        }

        let in_100 = f64::from(inside) * 100.0 / f64::from(RUNS);
        assert!((93.0..99.0).contains(&in_100), "{in_100}");
    }

    #[test]
    fn the_site_of_the_test_sees_the_object() {
        let truth = orbit(HIGH_KM, 10.0, 40.0, 30.0);
        let [latitude, longitude] = site_below(&truth);
        let site = site_km(latitude, longitude, 0.0, truth.epoch);
        let place = of_date_to_j2000(truth.epoch, truth.position_km(truth.epoch));

        let from_overhead = angle_deg(unit(site), direction_to(site, place));

        assert!(from_overhead < 60.0, "{from_overhead}");
    }
}
