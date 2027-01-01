//! The objects of a catalogue, read from element sets of three lines.

use std::collections::BTreeMap;

use satkit::{
    TLE,
    sgp4::{SGP4Error, sgp4},
};
use tracker_orbit::{Duration, Instant, RING_STEPS, direction_to, teme_to_j2000};

const DAY_S: f64 = 86_400.0;

/// The orbit of an object, as the catalogue publishes it.
#[derive(Debug, Clone)]
pub struct Orbit {
    elements: TLE,
}

impl Orbit {
    /// How stretched the orbit is: 0 for a circle, and nearly 1 for a very long ellipse.
    #[must_use]
    pub fn eccentricity(&self) -> f64 {
        self.elements.eccen
    }

    /// The time that the elements are for.
    #[must_use]
    pub fn epoch(&self) -> Instant {
        self.elements.epoch
    }

    /// The position at `time` in km, from the equinox of the date, as [`earth_angle`] counts.
    /// `None` when the elements give no position then.
    ///
    /// [`earth_angle`]: tracker_orbit::earth_angle
    #[must_use]
    pub fn position_km(&self, time: Instant) -> Option<[f64; 3]> {
        self.positions_km(&[time])?.first().copied()
    }

    // TODO: check that a catalogue orbit is drawn with its true shape, elliptical or circular.
    /// One turn of the orbit from `time`, as points. Empty when the elements give no orbit.
    #[must_use]
    pub fn ring_km(&self, time: Instant) -> Vec<[f64; 3]> {
        // With no turns in a day the step has no end. The times then stop at the last time that
        // `satkit` can hold, and the model gives no position, so the ring is empty.
        let step_s = DAY_S / self.elements.mean_motion / f64::from(RING_STEPS);
        let times: Vec<Instant> = (0..=RING_STEPS)
            .map(|step| time + Duration::from_seconds(step_s * f64::from(step)))
            .collect();
        self.positions_km(&times).unwrap_or_default()
    }

    /// The direction to the object from each place at its time, both in the frame of J2000.
    /// `None` when the elements give no position at one of the times.
    #[must_use]
    pub fn seen_from(&self, observers: &[(Instant, [f64; 3])]) -> Option<Vec<[f64; 3]>> {
        let times: Vec<Instant> = observers.iter().map(|(time, _)| *time).collect();
        let positions = self.positions_km(&times)?;
        Some(
            observers
                .iter()
                .zip(positions)
                .map(|(&(time, observer_km), position)| {
                    direction_to(observer_km, teme_to_j2000(time, position))
                })
                .collect(),
        )
    }

    /// The position at each of `times`, or `None` when one of them has none.
    fn positions_km(&self, times: &[Instant]) -> Option<Vec<[f64; 3]>> {
        // `sgp4` keeps its set-up in the elements, so it takes a copy of them.
        let state = sgp4(&mut self.elements.clone(), times).ok()?;
        if state
            .errcode
            .iter()
            .any(|code| *code != SGP4Error::SGP4Success)
        {
            return None;
        }
        Some(
            (0..times.len())
                .map(|at| [0, 1, 2].map(|axis| state.pos[(axis, at)] / 1_000.0))
                .collect(),
        )
    }
}

#[derive(Debug, Clone)]
pub struct Object {
    /// The number of the object in the catalogue.
    pub number: i32,
    /// The international designator, such as `98067A`.
    pub designator: String,
    pub name: String,
    /// Each set of elements for the object. There is at least one.
    pub orbits: Vec<Orbit>,
}

/// The objects in `text`, in number order. A set that cannot be read, or whose check digits are
/// wrong, is left out.
#[must_use]
pub fn read(text: &str) -> Vec<Object> {
    let mut objects = BTreeMap::new();
    let sets = TLE::records(text.lines())
        .check_checksums(true)
        .filter_map(Result::ok);
    for elements in sets {
        objects
            .entry(elements.sat_num)
            .or_insert_with(|| Object {
                number: elements.sat_num,
                designator: elements.intl_desig.clone(),
                name: elements.name.clone(),
                orbits: Vec::new(),
            })
            .orbits
            .push(Orbit { elements });
    }
    objects.into_values().collect()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rstest::rstest;

    use super::*;
    use crate::made_up_elements::{stretched, three_lines};

    fn epoch() -> Instant {
        Instant::from_datetime(2030, 1, 2, 3, 0, 0.0).unwrap()
    }

    fn radius([x, y, z]: [f64; 3]) -> f64 {
        x.hypot(y).hypot(z)
    }

    /// `text` with some characters changed, and the check digits then set right, so that the
    /// fields themselves are tried.
    fn damaged(text: &str, edits: &[(usize, usize, char)]) -> String {
        let mut lines: Vec<Vec<char>> = text.lines().map(|line| line.chars().collect()).collect();
        for &(line, at, with) in edits {
            let length = lines[line].len();
            lines[line][at % length] = with;
        }
        for line in &mut lines[1..] {
            let sum: u32 = line[..68]
                .iter()
                .map(|&c| c.to_digit(10).unwrap_or(u32::from(c == '-')))
                .sum();
            line[68] = char::from_digit(sum % 10, 10).expect("a digit below ten");
        }
        lines
            .iter()
            .map(|line| line.iter().collect::<String>() + "\n")
            .collect()
    }

    proptest! {
        // A reply or a saved file can be damaged in any way. That must not stop the app.
        #[test]
        fn damaged_element_sets_give_real_places_or_none(
            edits in prop::collection::vec(
                // Mostly digits, so that many damaged sets are still read and reach the model.
                (
                    1..3_usize,
                    0..69_usize,
                    prop_oneof![
                        8 => prop::char::range('0', '9'),
                        1 => prop::char::range(' ', '~'),
                        1 => Just('é'),
                    ],
                ),
                1..8,
            ),
        ) {
            let text = damaged(&three_lines(3, epoch(), 1.002_7, 10.0), &edits);

            for orbit in read(&text).iter().flat_map(|object| &object.orbits) {
                let ring = orbit.ring_km(epoch());
                prop_assert!(ring.is_empty() || ring.len() == RING_STEPS as usize + 1);
                let place = orbit.position_km(epoch());
                prop_assert!(ring.iter().chain(&place).flatten().all(|part| part.is_finite()));
            }
        }
    }

    #[test]
    fn reads_each_object_once_with_all_of_its_elements() {
        let text = [
            three_lines(7, epoch(), 1.0, 0.0),
            three_lines(3, epoch(), 2.0, 90.0),
            three_lines(7, epoch() + Duration::from_days(1.0), 1.0, 10.0),
        ]
        .concat();

        let objects = read(&text);

        let found: Vec<_> = objects
            .iter()
            .map(|object| {
                (
                    object.number,
                    object.name.as_str(),
                    object.designator.as_str(),
                    object.orbits.len(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [(3, "MADE UP 3", "30003A", 1), (7, "MADE UP 7", "30007A", 2)]
        );
        assert_eq!(objects[0].orbits[0].epoch(), epoch());
    }

    #[test]
    fn leaves_out_a_set_with_a_wrong_check_digit() {
        let good = three_lines(3, epoch(), 1.0, 0.0);
        let mut bad = three_lines(7, epoch(), 1.0, 0.0).trim_end().to_owned();
        let digit = bad.pop().unwrap().to_digit(10).unwrap();
        bad.push(char::from_digit((digit + 1) % 10, 10).unwrap());

        let objects = read(&format!("{bad}\n{good}"));

        assert_eq!(objects.len(), 1);
        assert_eq!(objects[0].number, 3);
    }

    #[rstest]
    #[case::nothing("")]
    #[case::a_refused_login("{\"Login\":\"Failed\"}")]
    #[case::a_page("<html>\n<body>busy</body>\n</html>")]
    #[case::odd_letters("1 é\n2 é")]
    #[case::short_lines("0 A\n1 2\n2 2")]
    fn text_with_no_element_sets_holds_no_object(#[case] text: &str) {
        assert!(read(text).is_empty());
    }

    #[test]
    fn says_how_stretched_the_orbit_is() {
        let objects = read(&stretched(3, epoch(), 1.0, 0.0, 0.25));

        assert!((objects[0].orbits[0].eccentricity() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn places_a_high_object_far_out_and_draws_one_turn() {
        let objects = read(&three_lines(3, epoch(), 1.002_7, 0.0));
        let orbit = &objects[0].orbits[0];

        let position = orbit.position_km(epoch()).unwrap();
        let ring = orbit.ring_km(epoch());

        assert!((radius(position) - 42_164.0).abs() < 100.0, "{position:?}");
        assert_eq!(ring.len(), RING_STEPS as usize + 1);
        assert_eq!(ring[0], position);
        // The turn closes, and half way it is on the far side.
        let apart = |a: [f64; 3], b: [f64; 3]| radius([0, 1, 2].map(|axis| a[axis] - b[axis]));
        assert!(apart(ring[0], ring[ring.len() - 1]) < 100.0);
        assert!(apart(ring[0], ring[ring.len() / 2]) > 80_000.0);
    }

    #[test]
    fn gives_no_position_where_the_orbit_goes_into_the_earth() {
        // Fourteen turns a day is a low orbit, so half of it as a long ellipse is underground.
        let objects = read(&stretched(3, epoch(), 14.0, 0.0, 0.5));
        let orbit = &objects[0].orbits[0];

        assert_eq!(orbit.position_km(epoch()), None);
        assert_eq!(orbit.ring_km(epoch()), Vec::<[f64; 3]>::new());
    }

    #[test]
    fn draws_no_part_of_a_turn_that_goes_into_the_earth() {
        // It starts at the far end, so it has a place then, though not for the whole turn.
        let objects = read(&stretched(3, epoch(), 14.0, 180.0, 0.5));
        let orbit = &objects[0].orbits[0];

        assert!(orbit.position_km(epoch()).is_some());
        assert_eq!(orbit.ring_km(epoch()), Vec::<[f64; 3]>::new());
    }

    #[test]
    fn draws_no_orbit_for_an_object_that_does_not_turn() {
        let mut objects = read(&three_lines(3, epoch(), 1.0, 0.0));
        let orbit = &mut objects[0].orbits[0];
        orbit.elements.mean_motion = 0.0;

        assert_eq!(orbit.ring_km(epoch()), Vec::<[f64; 3]>::new());
    }
}
