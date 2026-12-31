//! Finds the objects of a catalogue that could explain the sightings of one object.

use tracker_orbit::{Sighting, angle_deg};

use crate::{Object, Orbit};

/// The farthest that an object can be from the sightings and still be listed, in arcminutes. A
/// limit for a match cannot be wider.
pub const NEAR_ARCMIN: f64 = 60.0;
/// The most objects that are listed, unless more are within the limits.
const LISTED: usize = 5;

/// How close a match must be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub position_arcmin: f64,
    pub motion_percent: f64,
}

/// A catalogue object near the sightings.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub number: i32,
    pub designator: String,
    pub name: String,
    /// The largest angle between a sighting and where the elements put the object.
    pub position_arcmin: f64,
    /// How much the measured motion differs from the predicted one, in percent of the
    /// predicted motion. It covers both speed and direction.
    pub motion_percent: f64,
    pub orbit: Orbit,
}

impl Candidate {
    /// Whether the object is close enough to be the one that was seen.
    #[must_use]
    pub fn within(&self, limits: Limits) -> bool {
        self.position_arcmin <= limits.position_arcmin && self.moves_as_seen(limits)
    }

    /// Whether the motion of the object is close enough to the measured one.
    #[must_use]
    pub fn moves_as_seen(&self, limits: Limits) -> bool {
        self.motion_percent <= limits.motion_percent
    }
}

/// The objects near the sightings: those within the limits first, then the nearest. It needs
/// sightings at two times or more, and lists nothing with less.
#[must_use]
pub fn search(objects: &[Object], sightings: &[Sighting], limits: Limits) -> Vec<Candidate> {
    let mut sightings = sightings.to_vec();
    sightings.sort_by_key(|sighting| sighting.time);
    let (Some(first), Some(last)) = (sightings.first(), sightings.last()) else {
        return Vec::new();
    };
    if last.time <= first.time {
        return Vec::new();
    }
    let found = objects
        .iter()
        .filter_map(|object| compare(object, &sightings))
        .collect();
    rank(found, limits)
}

/// How `object` differs from the sightings, which are in time order and at two times or more.
/// `None` when its elements give no position at one of them.
fn compare(object: &Object, sightings: &[Sighting]) -> Option<Candidate> {
    let first = sightings.first()?.time;
    let age = |orbit: &Orbit| (orbit.epoch() - first).as_seconds().abs();
    let orbit = object
        .orbits
        .iter()
        .min_by(|a, b| age(a).total_cmp(&age(b)))?;
    let observers: Vec<_> = sightings
        .iter()
        .map(|sighting| (sighting.time, sighting.observer_km))
        .collect();
    let predicted = orbit.seen_from(&observers)?;
    // A distance that is not a number is the largest, so it cannot pass as a match.
    let farthest = predicted
        .iter()
        .zip(sightings)
        .map(|(predicted, sighting)| angle_deg(*predicted, sighting.direction))
        .max_by(f64::total_cmp)?;
    let step = |from: [f64; 3], to: [f64; 3]| [0, 1, 2].map(|axis| to[axis] - from[axis]);
    let measured = step(sightings.first()?.direction, sightings.last()?.direction);
    let expected = step(*predicted.first()?, *predicted.last()?);
    let length = |v: [f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
    Some(Candidate {
        number: object.number,
        designator: object.designator.clone(),
        name: object.name.clone(),
        position_arcmin: farthest * 60.0,
        motion_percent: 100.0 * length(step(expected, measured)) / length(expected),
        orbit: orbit.clone(),
    })
}

/// The candidates to show, in order.
fn rank(mut found: Vec<Candidate>, limits: Limits) -> Vec<Candidate> {
    found.retain(|candidate| candidate.position_arcmin <= NEAR_ARCMIN);
    found.sort_by(|a, b| {
        b.within(limits)
            .cmp(&a.within(limits))
            .then_with(|| a.position_arcmin.total_cmp(&b.position_arcmin))
    });
    let within = found
        .iter()
        .filter(|candidate| candidate.within(limits))
        .count();
    found.truncate(within.max(LISTED));
    found
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_orbit::{Duration, Instant, direction, direction_to, site_km, teme_to_j2000};

    use super::*;
    use crate::{made_up_elements::three_lines, read};

    /// One turn of the Earth against the stars for each day.
    const HIGH: f64 = 1.002_7;
    const LIMITS: Limits = Limits {
        position_arcmin: 5.0,
        motion_percent: 5.0,
    };

    fn start() -> Instant {
        Instant::from_datetime(2030, 1, 2, 3, 0, 0.0).unwrap()
    }

    fn later(seconds: f64) -> Instant {
        start() + Duration::from_seconds(seconds)
    }

    fn object(number: i32, angle_deg: f64) -> Object {
        read(&three_lines(number, start(), HIGH, angle_deg)).remove(0)
    }

    /// What a telescope sees of `object`, at the start and the end of three exposures.
    fn sightings(object: &Object) -> Vec<Sighting> {
        [0.0, 10.0, 20.0, 30.0, 40.0, 50.0]
            .map(|seconds| {
                let time = later(seconds);
                let observer_km = site_km(10.0, 20.0, 300.0, time);
                let position = object.orbits[0].position_km(time).unwrap();
                Sighting {
                    time,
                    direction: direction_to(observer_km, teme_to_j2000(time, position)),
                    observer_km,
                }
            })
            .to_vec()
    }

    fn numbers(candidates: &[Candidate]) -> Vec<i32> {
        candidates
            .iter()
            .map(|candidate| candidate.number)
            .collect()
    }

    #[test]
    fn the_object_that_was_seen_comes_first_and_is_within_the_limits() {
        // 4 is half a degree along the orbit, and 5 is far off.
        let objects = [object(4, 100.5), object(5, 130.0), object(3, 100.0)];

        let found = search(&objects, &sightings(&objects[2]), LIMITS);

        assert_eq!(numbers(&found), [3, 4]);
        let seen = &found[0];
        assert!(seen.within(LIMITS), "{seen:?}");
        assert!(seen.position_arcmin < 0.001 && seen.motion_percent < 0.001);
        assert_eq!(seen.name, "MADE UP 3");
        assert_eq!(seen.designator, "30003A");
        assert!(!found[1].within(LIMITS));
        // Half a degree at the middle of the Earth is a little more from its surface.
        assert!((30.0..40.0).contains(&found[1].position_arcmin));
    }

    #[test]
    fn nothing_is_within_the_limits_without_the_object() {
        let seen = object(3, 100.0);

        let found = search(
            &[object(4, 100.5), object(5, 130.0)],
            &sightings(&seen),
            LIMITS,
        );

        assert_eq!(numbers(&found), [4]);
        assert!(!found[0].within(LIMITS));
    }

    #[test]
    fn the_position_is_that_of_the_farthest_sighting() {
        let seen = object(3, 100.0);
        let mut moved = sightings(&seen);
        // A third sighting, 10 arcminutes to the north.
        let [x, y, z] = moved[2].direction;
        let (ra, dec) = (y.atan2(x).to_degrees(), z.asin().to_degrees());
        moved[2].direction = direction(ra, dec + 10.0 / 60.0);

        let found = search(&[seen], &moved, LIMITS);

        assert!((found[0].position_arcmin - 10.0).abs() < 0.01);
    }

    // The sightings are a little farther apart than the object moves, or a little nearer.
    #[rstest]
    #[case::a_little_faster(1.04, 4.0, true)]
    #[case::too_fast(1.06, 6.0, false)]
    #[case::too_slow(0.94, 6.0, false)]
    fn compares_the_motion(#[case] times: f64, #[case] percent: f64, #[case] within: bool) {
        let seen = object(3, 100.0);
        let mut moved = sightings(&seen);
        let first = moved[0].direction;
        for sighting in &mut moved {
            sighting.direction = [0, 1, 2]
                .map(|axis| first[axis] + times * (sighting.direction[axis] - first[axis]));
        }

        let found = search(&[seen], &moved, LIMITS);

        assert!(
            (found[0].motion_percent - percent).abs() < 0.01,
            "{found:?}"
        );
        assert!(found[0].position_arcmin < 1.0);
        assert_eq!(found[0].within(LIMITS), within);
    }

    #[test]
    fn takes_the_elements_that_are_nearest_in_time() {
        let truth = read(&three_lines(3, later(3_600.0), HIGH, 100.0)).remove(0);
        // An older set that would put the object elsewhere, before and after the right one.
        let old = three_lines(3, start() - Duration::from_days(10.0), HIGH, 200.0);
        for text in [
            format!("{old}{}", three_lines(3, later(3_600.0), HIGH, 100.0)),
            format!("{}{old}", three_lines(3, later(3_600.0), HIGH, 100.0)),
        ] {
            let found = search(&read(&text), &sightings(&truth), LIMITS);

            assert!(found[0].position_arcmin < 0.001, "{found:?}");
            // Element sets round their time to some hundreds of microseconds.
            let off = (found[0].orbit.epoch() - later(3_600.0)).as_seconds();
            assert!(off.abs() < 0.01, "{off}");
        }
    }

    #[test]
    fn leaves_out_an_object_that_has_no_position() {
        // A low orbit this long goes into the Earth.
        let gone = read(&crate::made_up_elements::stretched(
            4,
            start(),
            14.0,
            0.0,
            0.5,
        ))
        .remove(0);
        let seen = object(3, 100.0);
        let sightings = sightings(&seen);

        let found = search(&[gone, seen], &sightings, LIMITS);

        assert_eq!(numbers(&found), [3]);
    }

    #[rstest]
    #[case::none(0)]
    #[case::one(1)]
    fn lists_nothing_without_two_times(#[case] count: usize) {
        let seen = object(3, 100.0);
        let mut few = sightings(&seen);
        few.truncate(count);

        assert!(search(&[seen], &few, LIMITS).is_empty());
    }

    #[test]
    fn two_sightings_at_one_time_show_no_motion() {
        let seen = object(3, 100.0);
        let one = sightings(&seen)[0];

        assert!(search(&[seen], &[one, one], LIMITS).is_empty());
    }

    #[test]
    fn the_order_of_the_sightings_does_not_matter() {
        let seen = object(3, 100.0);
        let mut back = sightings(&seen);
        back.reverse();

        let found = search(&[seen], &back, LIMITS);

        assert!(found[0].motion_percent < 0.001, "{found:?}");
    }

    fn candidate(number: i32, position_arcmin: f64, motion_percent: f64) -> Candidate {
        Candidate {
            number,
            designator: String::new(),
            name: String::new(),
            position_arcmin,
            motion_percent,
            orbit: object(number, 0.0).orbits.remove(0),
        }
    }

    #[rstest]
    #[case::at_both_limits(5.0, 5.0, true)]
    #[case::too_far(5.001, 0.0, false)]
    #[case::wrong_motion(0.0, 5.001, false)]
    #[case::motion_that_is_no_number(0.0, f64::NAN, false)]
    fn knows_what_is_within_the_limits(
        #[case] position: f64,
        #[case] motion: f64,
        #[case] within: bool,
    ) {
        assert_eq!(candidate(1, position, motion).within(LIMITS), within);
    }

    #[test]
    fn lists_what_is_within_the_limits_before_what_is_nearer() {
        let found = vec![candidate(1, 1.0, 9.0), candidate(2, 4.0, 1.0)];

        assert_eq!(numbers(&rank(found, LIMITS)), [2, 1]);
    }

    #[test]
    fn lists_nothing_farther_than_a_degree() {
        let found = vec![candidate(1, 60.001, 0.0), candidate(2, 60.0, 0.0)];

        assert_eq!(numbers(&rank(found, LIMITS)), [2]);
    }

    #[test]
    fn lists_the_five_nearest() {
        let found = [30.0, 10.0, 50.0, 20.0, 40.0, 25.0, 15.0]
            .into_iter()
            .zip(1..)
            .map(|(position, number)| candidate(number, position, 0.0))
            .collect();

        assert_eq!(numbers(&rank(found, LIMITS)), [2, 7, 4, 6, 1]);
    }

    #[test]
    fn lists_all_that_are_within_the_limits() {
        let mut found: Vec<Candidate> = (1..=7)
            .map(|number| candidate(number, f64::from(number) * 0.5, 0.0))
            .collect();
        found.push(candidate(8, 20.0, 0.0));

        assert_eq!(numbers(&rank(found, LIMITS)), [1, 2, 3, 4, 5, 6, 7]);
    }
}
