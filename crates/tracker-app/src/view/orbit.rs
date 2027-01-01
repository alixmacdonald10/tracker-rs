//! The orbits of the shown group: what the globe draws of them, and what the window says.

use tracker_session::{ALONG_ARCSEC, Candidate, Instant, OrbitFit, Search, apart_deg};

use super::{Tracker, analysis::Run, theme::Mark};
use crate::globe::OrbitPath;

/// What is known about the orbit of the object of the shown group.
#[derive(Default)]
pub(super) struct Known<'a> {
    /// The catalogue object that matches the streaks.
    matched: Option<&'a Candidate>,
    /// Whether the orbit of the match is stretched.
    stretched: bool,
    /// Our orbits, the best first. `None` until there are streaks to fit, and empty when no
    /// orbit fits them.
    fitted: Option<&'a [OrbitFit]>,
    /// The number of images whose streaks our orbits are fitted to.
    images: usize,
}

/// What the window says about the orbits, under the globe.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Notes {
    /// Each orbit that is drawn: its line, and what it is.
    pub legend: Vec<(Mark, String)>,
    /// The distance and the tilt of our best orbit.
    pub figures: Option<(String, String)>,
    pub lines: Vec<String>,
}

impl Tracker {
    pub(super) fn known_orbit(&self) -> Known<'_> {
        known(self.analyses.get(&self.shown.group), self.shown_search())
    }

    /// How far apart our orbit and the catalogue orbit are at `time`, when there are both.
    pub(super) fn apart(&self, time: Instant) -> Option<String> {
        let found = self.shown_match()?;
        let Some(Run::Done(analysis, _, fitted)) = self.analyses.get(&self.shown.group) else {
            return None;
        };
        let shot = analysis.images.first()?.shot.as_ref()?;
        apart_deg(shot, &fitted.first()?.orbit, &found.orbit, time).map(apart_words)
    }
}

/// What the analysis of a group and the search of the catalogue say about its orbit.
fn known<'a>(run: Option<&'a Run>, search: Option<&'a Search>) -> Known<'a> {
    let Some(Run::Done(analysis, _, fitted)) = run else {
        return Known::default();
    };
    let streaks = analysis.streaks();
    Known {
        matched: search.and_then(Search::matched),
        stretched: search.is_some_and(Search::stretched),
        fitted: (streaks > 0).then_some(fitted.as_slice()),
        images: streaks,
    }
}

/// The orbits that the globe draws at `time`, and the words under it. `epoch` is the time of
/// the images.
pub(super) fn drawn(known: &Known, epoch: Instant, time: Instant) -> (Vec<OrbitPath>, Notes) {
    let mut paths = Vec::new();
    let mut notes = Notes::default();
    if let Some(found) = known.matched
        && let Some(path) = OrbitPath::catalogue(&found.orbit, epoch, time)
    {
        paths.push(path);
        let words = format!("Catalogue orbit of {}, no error bar", found.name);
        notes.legend.push((Mark::CatalogueOrbit, words));
    }
    let beside = !paths.is_empty();
    match known.fitted.map(<[_]>::split_first) {
        Some(Some((best, others))) => {
            paths.push(OrbitPath::fitted(&best.orbit, time));
            let rough = if beside { "assumes" } else { "rough, assumes" };
            let images = known.images;
            let words = format!("Our orbit from {images} images, {rough} a circle");
            notes.legend.push((Mark::FittedOrbit, words));
            notes.figures = Some((distance_of(best), tilt_of(best)));
            let ends = format!("The ± assumes streak ends good to {ALONG_ARCSEC}″");
            notes.lines.push(ends);
            if beside && known.stretched {
                let warning = "The catalogue orbit is stretched, so our circle can be far off";
                notes.lines.push(warning.to_owned());
            }
            let also = |other| {
                let (distance, tilt) = (distance_of(other), tilt_of(other));
                format!("Another circle also fits: distance {distance}, tilt {tilt}")
            };
            notes.lines.extend(others.iter().map(also));
        }
        Some(None) => notes.lines.push("No orbit fits these streaks".to_owned()),
        None => {}
    }
    (paths, notes)
}

/// The distance of `fit` with its plus or minus.
fn distance_of(fit: &OrbitFit) -> String {
    let distance = with_commas(fit.distance_km.round());
    // Rounded up, so that it is never shown as exact.
    let plus_or_minus = with_commas(fit.plus_or_minus_km.ceil());
    format!("{distance} ± {plus_or_minus} km")
}

/// The tilt of `fit` from the equator.
fn tilt_of(fit: &OrbitFit) -> String {
    format!("{:.1}°", fit.orbit.tilt_deg)
}

/// A whole number that is not negative, with a comma before each group of three digits.
fn with_commas(number: f64) -> String {
    let digits = format!("{number:.0}");
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn apart_words(degrees: f64) -> String {
    let how_far = if degrees < 0.005 {
        "less than 0.01°".to_owned()
    } else {
        format!("{degrees:.2}°")
    };
    format!(
        "Our orbit and the catalogue orbit differ by {how_far} at this time, as seen from the \
         telescope"
    )
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_session::{Analysis, CircularOrbit, Day, Limits, Measured, Streak};

    use super::*;
    use crate::{
        globe::{CATALOGUE, FITTED},
        made_up_elements::{stretched, three_lines},
        view::candidates::Catalogue,
    };

    const SOLID_LINE: &str = "Catalogue orbit of MADE UP 3, no error bar";
    const NO_FIT_LINE: &str = "No orbit fits these streaks";
    const ENDS_LINE: &str = "The ± assumes streak ends good to 2″";
    const WARNING_LINE: &str = "The catalogue orbit is stretched, so our circle can be far off";

    fn solid() -> (Mark, String) {
        (Mark::CatalogueOrbit, SOLID_LINE.to_owned())
    }

    fn dashed(words: &str) -> (Mark, String) {
        (Mark::FittedOrbit, words.to_owned())
    }

    fn figures(distance: &str, tilt: &str) -> (String, String) {
        (distance.to_owned(), tilt.to_owned())
    }

    fn epoch() -> Instant {
        Instant::from_datetime(2030, 1, 2, 0, 0, 0.0).unwrap()
    }

    fn candidate(elements: &str) -> Candidate {
        let object = tracker_catalogue::read(elements).remove(0);
        Candidate {
            number: object.number,
            designator: object.designator,
            name: object.name,
            position_arcmin: 0.5,
            motion_percent: 1.0,
            orbit: object.orbits[0].clone(),
        }
    }

    fn high() -> Candidate {
        candidate(&three_lines(3, epoch(), 1.002_7, 0.0))
    }

    fn fit(distance_km: f64, plus_or_minus_km: f64, tilt_deg: f64) -> OrbitFit {
        OrbitFit {
            orbit: CircularOrbit {
                radius_km: 42_164.0,
                tilt_deg,
                node_deg: 40.0,
                angle_deg: 0.0,
                epoch: epoch(),
            },
            distance_km,
            plus_or_minus_km,
        }
    }

    fn shown(known: &Known) -> (Vec<u32>, Notes) {
        let (paths, notes) = drawn(known, epoch(), epoch());
        (paths.iter().map(|path| path.colour).collect(), notes)
    }

    #[test]
    fn with_nothing_known_it_draws_no_orbit_and_says_nothing() {
        let (colours, notes) = shown(&Known::default());

        assert!(colours.is_empty(), "{colours:?}");
        assert_eq!(notes, Notes::default());
    }

    #[test]
    fn draws_our_orbit_over_the_catalogue_orbit() {
        let found = high();
        let fits = [fit(36_123.4, 79.2, 10.25)];
        let known = Known {
            matched: Some(&found),
            stretched: false,
            fitted: Some(&fits),
            images: 3,
        };

        let (colours, notes) = shown(&known);

        // The order of drawing: ours goes on top.
        assert_eq!(colours, [CATALOGUE, FITTED]);
        assert_eq!(
            notes.legend,
            [solid(), dashed("Our orbit from 3 images, assumes a circle")]
        );
        assert_eq!(notes.figures, Some(figures("36,123 ± 80 km", "10.2°")));
        assert_eq!(notes.lines, [ENDS_LINE]);
    }

    #[test]
    fn with_no_match_our_orbit_is_alone_and_called_rough() {
        let fits = [fit(36_123.4, 79.2, 10.25)];
        let known = Known {
            fitted: Some(&fits),
            images: 2,
            // There is no match for the warning to be about.
            stretched: true,
            ..Known::default()
        };

        let (colours, notes) = shown(&known);

        assert_eq!(colours, [FITTED]);
        assert_eq!(
            notes.legend,
            [dashed("Our orbit from 2 images, rough, assumes a circle")]
        );
        assert_eq!(notes.figures, Some(figures("36,123 ± 80 km", "10.2°")));
        assert_eq!(notes.lines, [ENDS_LINE]);
    }

    #[test]
    fn warns_of_a_stretched_catalogue_orbit() {
        let found = high();
        let fits = [fit(36_000.0, 80.0, 1.0)];
        let known = Known {
            matched: Some(&found),
            stretched: true,
            fitted: Some(&fits),
            images: 3,
        };

        let (_, notes) = shown(&known);

        assert_eq!(notes.lines, [ENDS_LINE, WARNING_LINE]);
    }

    #[test]
    fn lists_the_other_circles_that_fit() {
        let fits = [
            fit(6_005.8, 4.8, 0.6),
            fit(3_270.3, 61.1, 3.1),
            fit(999.5, 0.2, 90.0),
        ];
        let known = Known {
            fitted: Some(&fits),
            images: 3,
            ..Known::default()
        };

        let (colours, notes) = shown(&known);

        assert_eq!(colours, [FITTED]);
        assert_eq!(notes.figures, Some(figures("6,006 ± 5 km", "0.6°")));
        assert_eq!(
            notes.lines,
            [
                ENDS_LINE,
                "Another circle also fits: distance 3,270 ± 62 km, tilt 3.1°",
                "Another circle also fits: distance 1,000 ± 1 km, tilt 90.0°",
            ]
        );
    }

    #[test]
    fn says_when_no_orbit_fits_and_keeps_the_catalogue_orbit() {
        let found = high();
        let known = Known {
            matched: Some(&found),
            fitted: Some(&[]),
            images: 3,
            ..Known::default()
        };

        let (colours, notes) = shown(&known);

        assert_eq!(colours, [CATALOGUE]);
        assert_eq!(notes.legend, [solid()]);
        assert_eq!(notes.figures, None);
        assert_eq!(notes.lines, [NO_FIT_LINE]);
    }

    #[test]
    fn says_when_no_orbit_fits_and_there_is_nothing_else_to_draw() {
        let known = Known {
            fitted: Some(&[]),
            images: 3,
            ..Known::default()
        };

        let (colours, notes) = shown(&known);

        assert!(colours.is_empty(), "{colours:?}");
        assert!(notes.legend.is_empty(), "{notes:?}");
        assert_eq!(notes.lines, [NO_FIT_LINE]);
    }

    #[test]
    fn a_catalogue_orbit_with_no_place_is_not_claimed_to_be_drawn() {
        // Low and long, so that it goes into the Earth.
        let lost = candidate(&stretched(3, epoch(), 14.0, 0.0, 0.5));
        let fits = [fit(36_000.0, 80.0, 1.0)];
        let known = Known {
            matched: Some(&lost),
            stretched: true,
            fitted: Some(&fits),
            images: 3,
        };

        let (colours, notes) = shown(&known);

        assert_eq!(colours, [FITTED]);
        assert_eq!(
            notes.legend,
            [dashed("Our orbit from 3 images, rough, assumes a circle")]
        );
        assert_eq!(notes.lines, [ENDS_LINE]);
    }

    /// A finished analysis with this many streaks and these orbits.
    fn done(streaks: usize, fitted: Vec<OrbitFit>) -> Run {
        let images = (0..3)
            .map(|index| Measured {
                index,
                width: 100,
                height: 100,
                detection: None,
                streak: (index < streaks).then_some(Streak {
                    start: [1.0, 1.0],
                    end: [2.0, 2.0],
                    strength: 3.0,
                }),
                shot: None,
            })
            .collect();
        Run::Done(Analysis { images }, Catalogue::Found(None), fitted)
    }

    fn search(eccentricity: f64) -> Search {
        Search {
            day: Day::of(epoch()),
            limits: Limits {
                position_arcmin: 5.0,
                motion_percent: 10.0,
            },
            eccentricity,
            candidates: vec![high()],
        }
    }

    #[test]
    fn there_are_no_orbits_to_speak_of_before_there_are_streaks() {
        for run in [
            None,
            Some(Run::Failed("why".to_owned())),
            Some(done(0, Vec::new())),
        ] {
            let known = known(run.as_ref(), None);

            assert!(known.fitted.is_none() && known.matched.is_none());
        }
    }

    #[test]
    fn takes_the_orbits_of_the_analysis_and_the_match_of_the_search() {
        let run = done(2, vec![fit(36_000.0, 80.0, 1.0)]);
        let found = search(0.00001);

        let known = known(Some(&run), Some(&found));

        assert_eq!(known.images, 2);
        assert_eq!(known.fitted.map(<[_]>::len), Some(1));
        assert_eq!(known.matched.map(|candidate| candidate.number), Some(3));
        // The made-up orbit is more stretched than this limit.
        assert!(known.stretched);
    }

    #[test]
    fn streaks_with_no_orbit_are_told_apart_from_no_streaks() {
        let run = done(3, Vec::new());
        let found = search(0.01);

        let known = known(Some(&run), Some(&found));

        assert_eq!(known.fitted, Some(&[][..]));
        assert!(!known.stretched);
    }

    #[rstest]
    #[case::small(0.0, "0")]
    #[case::three_digits(999.0, "999")]
    #[case::four_digits(1_000.0, "1,000")]
    #[case::five_digits(36_123.0, "36,123")]
    #[case::seven_digits(1_234_567.0, "1,234,567")]
    fn writes_a_number_with_commas(#[case] number: f64, #[case] text: &str) {
        assert_eq!(with_commas(number), text);
    }

    #[rstest]
    #[case::none(0.0, "less than 0.01°")]
    #[case::just_under(0.004_9, "less than 0.01°")]
    #[case::at_the_least(0.005, "0.01°")]
    #[case::some(0.031_2, "0.03°")]
    #[case::much(12.345, "12.35°")]
    fn says_how_far_apart_the_orbits_are(#[case] degrees: f64, #[case] how_far: &str) {
        assert_eq!(
            apart_words(degrees),
            format!(
                "Our orbit and the catalogue orbit differ by {how_far} at this time, as seen \
                 from the telescope"
            )
        );
    }
}
