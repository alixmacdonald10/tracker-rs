//! Fits an orbit to every local group. Where the images store an orbit, ours must put the
//! object within 100 km of the distance that the stored one gives.
//!
//! The images and the model are not in the repository, so this test is ignored by default. The
//! stored orbit is the answer and never an input. A failure names the check and the group
//! number, never a value from an image.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use satkit::{Instant, TLE, sgp4::sgp4};
use tracker_orbit::{site_km, teme_to_j2000};
use tracker_session::{Analysis, Model, OrbitFit, Settings, analyse, fit_orbits, open_folder};

const WITHIN_KM: f64 = 100.0;

#[test]
#[ignore = "needs the local images and the model"]
fn every_local_group_has_an_orbit_near_the_one_of_its_header() {
    let settings = Settings {
        model: path_in("TRACKER_MODEL"),
        ..Settings::default()
    };
    let folder = open_folder(&path_in("TRACKER_IMAGES")).expect("a readable image folder");
    let model = Model::default();
    assert!(!folder.groups.is_empty(), "the image folder has no groups");

    let mut failures = Vec::new();
    let (mut compared, mut worst_km) = (0, 0.0_f64);
    for (number, group) in folder.groups.iter().enumerate() {
        let mut fail = |what: &str| failures.push(format!("group {number}: {what}"));
        let analysis = match analyse(group, &settings, &model) {
            Ok(analysis) => analysis,
            Err(error) => {
                fail(&format!("analysis code {}", error.code()));
                continue;
            }
        };
        let Some(fitted) = fit_orbits(&analysis).into_iter().next() else {
            fail("no orbit");
            continue;
        };
        let Some(stored) = header_orbit(&group[0].path) else {
            continue;
        };
        compared += 1;
        let off_km = (fitted.distance_km - distance_km(&stored, &analysis, &fitted)).abs();
        if off_km.is_nan() || off_km > WITHIN_KM {
            fail("the distance is not that of the header orbit");
        }
        worst_km = worst_km.max(off_km);
    }

    assert!(failures.is_empty(), "{failures:#?}");
    assert!(compared > 0, "no image stores an orbit");
    // After the checks: the runner shows the output of a test that fails.
    println!(
        "{} groups have an orbit, {compared} with a stored orbit to compare, largest distance \
         difference {worst_km:.0} km",
        folder.groups.len()
    );
}

/// The distance that `stored` gives from the telescope at the epoch of `fitted`.
fn distance_km(stored: &TLE, analysis: &Analysis, fitted: &OrbitFit) -> f64 {
    let time: Instant = fitted.orbit.epoch;
    let site = analysis.images[0].shot.as_ref().expect("a file").site;
    let observer = site_km(site.latitude_deg, site.longitude_deg, site.altitude_m, time);
    let state = sgp4(&mut stored.clone(), &[time]).expect("a place on the stored orbit");
    let place = teme_to_j2000(time, [0, 1, 2].map(|axis| state.pos[(axis, 0)] / 1_000.0));
    (place[0] - observer[0])
        .hypot(place[1] - observer[1])
        .hypot(place[2] - observer[2])
}

/// The orbit that the header of `path` stores, if it stores one.
fn header_orbit(path: &Path) -> Option<TLE> {
    let bytes = fs::read(path).expect("a readable image");
    let cards: Vec<String> = bytes
        .chunks(80)
        .map(|card| String::from_utf8_lossy(card).into_owned())
        .take_while(|card| !card.starts_with("END "))
        .collect();
    let mut first = text_of(&cards, "TLE1    =")?.into_bytes();
    let second = text_of(&cards, "TLE2    =")?;
    // Some headers pad the day of the year with spaces, and leave the sign of an exponent
    // blank.
    for (places, with) in [(&[20, 21, 22][..], b'0'), (&[50, 59][..], b'+')] {
        for &at in places {
            if first.get(at) == Some(&b' ') {
                first[at] = with;
            }
        }
    }
    let first = String::from_utf8(first).expect("a line of plain letters");
    // The error can quote the header, so it is not shown.
    let Ok(orbit) = TLE::load_2line(&first, &second) else {
        panic!("a stored orbit cannot be read");
    };
    Some(orbit)
}

/// The text of the card that starts with `key`, with the `CONTINUE` cards that go on from it.
fn text_of(cards: &[String], key: &str) -> Option<String> {
    let quoted = |card: &str| Some(card[card.find('\'')? + 1..card.rfind('\'')?].to_owned());
    let at = cards.iter().position(|card| card.starts_with(key))?;
    let mut text = quoted(&cards[at])?;
    for card in &cards[at + 1..] {
        if !(text.ends_with('&') && card.starts_with("CONTINUE")) {
            break;
        }
        text.pop();
        text.push_str(&quoted(card)?);
    }
    Some(text)
}

fn path_in(variable: &str) -> PathBuf {
    let value = env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set"));
    Path::new(&value).to_path_buf()
}
