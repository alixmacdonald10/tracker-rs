// Made-up element sets, as the catalogue gives them. The tests of two crates include this file.

use satkit::{Instant, TLE};

/// Three lines of elements for the made-up object `number`, on a nearly round orbit that turns
/// `turns_a_day` times. `angle_deg` is its place along the orbit at `epoch`.
pub fn three_lines(number: i32, epoch: Instant, turns_a_day: f64, angle_deg: f64) -> String {
    stretched(number, epoch, turns_a_day, angle_deg, 0.000_1)
}

/// The same, on an orbit of eccentricity `eccentricity`.
pub fn stretched(
    number: i32,
    epoch: Instant,
    turns_a_day: f64,
    angle_deg: f64,
    eccentricity: f64,
) -> String {
    let mut elements = TLE::new();
    elements.name = format!("MADE UP {number}");
    elements.sat_num = number;
    elements.intl_desig = format!("30{number:03}A");
    elements.epoch = epoch;
    elements.inclination = 10.0;
    elements.raan = 40.0;
    elements.eccen = eccentricity;
    elements.mean_anomaly = angle_deg.rem_euclid(360.0);
    elements.mean_motion = turns_a_day;
    let [name, first, second] = elements.to_3line().expect("made-up elements that fit");
    format!("0 {name}\n{first}\n{second}\n")
}
