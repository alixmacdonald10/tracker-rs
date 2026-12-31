//! Finds the catalogue objects that could explain the streaks of a group.

use tracker_catalogue::{Candidate, CatalogueError, Day, Limits, Orbit, load, search};
use tracker_image::SkyPosition;
use tracker_orbit::{Duration, Instant, Sighting, direction, site_km};

use crate::{Analysis, Settings, Shot};

/// Where the catalogue puts an object on one image: at the start and the end of the exposure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The place of the image in its group, counted from 0.
    pub index: usize,
    /// Columns and rows. They can be off the image.
    pub ends: [[f64; 2]; 2],
}

/// What the saved records say about the streaks of a group.
#[derive(Debug)]
pub struct Search {
    pub day: Day,
    pub limits: Limits,
    /// Those within the limits first, then the nearest.
    pub candidates: Vec<Candidate>,
    /// Where the match is on each measured image. Empty with no match.
    pub places: Vec<Place>,
}

impl Search {
    /// The candidate that is close enough to be the object, when there is one.
    #[must_use]
    pub fn matched(&self) -> Option<&Candidate> {
        self.candidates
            .first()
            .filter(|candidate| candidate.within(self.limits))
    }
}

#[derive(Debug)]
pub enum Identification {
    /// No records for this day are saved.
    NoCatalogue(Day),
    /// The saved records of this day cannot be used.
    BadCatalogue(Day, CatalogueError),
    Searched(Search),
}

/// Compares the streaks of `analysis` with the saved records of their day. `None` when there is
/// no streak to compare.
#[must_use]
pub fn identify(analysis: &Analysis, settings: &Settings) -> Option<Identification> {
    let sightings = sightings(analysis);
    let day = Day::of(sightings.first()?.time);
    let objects = match load(&settings.catalogue, day) {
        Ok(Some(objects)) => objects,
        Ok(None) => return Some(Identification::NoCatalogue(day)),
        Err(error) => return Some(Identification::BadCatalogue(day, error)),
    };
    let limits = settings.limits();
    let mut found = Search {
        day,
        limits,
        candidates: search(&objects, &sightings, limits),
        places: Vec::new(),
    };
    if let Some(matched) = found.matched() {
        found.places = places(analysis, &matched.orbit);
    }
    Some(Identification::Searched(found))
}

/// Each end of each streak that is on its image, as a direction from the telescope.
fn sightings(analysis: &Analysis) -> Vec<Sighting> {
    let mut sightings = Vec::new();
    for image in &analysis.images {
        let (Some(shot), Some(streak)) = (&image.shot, image.streak) else {
            continue;
        };
        let ends = streak.ends(image.width, image.height);
        for (end, after) in ends.into_iter().zip([0.0, shot.exposure_s]) {
            let Some([x, y]) = end else { continue };
            let sky = shot.wcs.pixel_to_sky(x, y);
            let time = shot.start + Duration::from_seconds(after);
            sightings.push(Sighting {
                time,
                direction: direction(sky.ra_deg, sky.dec_deg),
                observer_km: observer(shot, time),
            });
        }
    }
    sightings
}

/// Where `orbit` puts its object on each image of `analysis`.
fn places(analysis: &Analysis, orbit: &Orbit) -> Vec<Place> {
    let place = |index, shot: &Shot| {
        let observers = [0.0, shot.exposure_s].map(|after| {
            let time = shot.start + Duration::from_seconds(after);
            (time, observer(shot, time))
        });
        let [start, end] = orbit.seen_from(&observers)?.try_into().ok()?;
        let pixel = |[x, y, z]: [f64; 3]| {
            shot.wcs.sky_to_pixel(SkyPosition {
                ra_deg: y.atan2(x).to_degrees().rem_euclid(360.0),
                dec_deg: z.atan2(x.hypot(y)).to_degrees(),
            })
        };
        Some(Place {
            index,
            ends: [pixel(start)?, pixel(end)?],
        })
    };
    analysis
        .images
        .iter()
        .filter_map(|image| place(image.index, image.shot.as_ref()?))
        .collect()
}

/// Where the telescope of `shot` is at `time`.
fn observer(shot: &Shot, time: Instant) -> [f64; 3] {
    let site = shot.site;
    site_km(site.latitude_deg, site.longitude_deg, site.altitude_m, time)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        io::Cursor,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use rstest::rstest;
    use tracker_catalogue::{ErrorCode, read};
    use tracker_image::{Image, Streak};

    use super::*;
    use crate::{Measured, made_up_elements::three_lines, made_up_fits::fits_bytes_at};

    /// One turn of the Earth against the stars for each day.
    const HIGH: f64 = 1.002_7;
    const WIDTH: usize = 640;
    const HEIGHT: usize = 480;

    /// A new folder of records that is removed at the end of the test.
    struct Records(PathBuf);

    impl Records {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("tracker-identify-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn with(name: &str, text: &str) -> Self {
            let records = Self::new();
            fs::write(records.0.join(name), text).unwrap();
            records
        }

        fn settings(&self) -> Settings {
            Settings {
                catalogue: self.0.clone(),
                ..Settings::default()
            }
        }
    }

    impl Drop for Records {
        fn drop(&mut self) {
            // A test that fails part way must not hide its failure behind this one.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// `second` seconds after the start of the made-up night.
    fn time(second: u32) -> Instant {
        Instant::from_datetime(2030, 1, 2, 3, 4, f64::from(second)).unwrap()
    }

    fn elements(number: i32, angle_deg: f64) -> String {
        three_lines(number, time(0), HIGH, angle_deg)
    }

    /// The image that starts at `second`, pointed at where `orbit` is 20 seconds into the night.
    fn image(second: u32, orbit: &Orbit) -> Image {
        let site = image_at([0.0, 0.0], 0).site;
        let at = time(20);
        let observer = site_km(site.latitude_deg, site.longitude_deg, site.altitude_m, at);
        let [x, y, z] = orbit.seen_from(&[(at, observer)]).unwrap()[0];
        let centre = [
            y.atan2(x).to_degrees().rem_euclid(360.0),
            z.asin().to_degrees(),
        ];
        image_at(centre, second)
    }

    fn image_at(centre: [f64; 2], second: u32) -> Image {
        let date = format!("2030-01-02T03:04:{second:02}");
        let bytes = fits_bytes_at(centre, [WIDTH, HEIGHT], &date, [320.0, 240.0], |_, _| 1000);
        Image::read(Cursor::new(bytes)).unwrap()
    }

    /// The result for the image that starts at `second`, with the streak that `orbit` draws.
    fn measured(index: usize, second: u32, orbit: &Orbit) -> Measured {
        let image = image(second, orbit);
        let shot = Shot {
            site: image.site,
            start: image.start,
            exposure_s: image.exposure_s,
            wcs: image.wcs,
        };
        let [start, end] = [second, second + 10].map(|second| {
            let at = time(second);
            let [x, y, z] = orbit.seen_from(&[(at, observer(&shot, at))]).unwrap()[0];
            let sky = SkyPosition {
                ra_deg: y.atan2(x).to_degrees().rem_euclid(360.0),
                dec_deg: z.asin().to_degrees(),
            };
            shot.wcs.sky_to_pixel(sky).unwrap()
        });
        Measured {
            index,
            width: WIDTH,
            height: HEIGHT,
            detection: None,
            streak: Some(Streak {
                start,
                end,
                strength: 3.0,
            }),
            shot: Some(shot),
        }
    }

    fn orbit(number: i32, angle_deg: f64) -> Orbit {
        read(&elements(number, angle_deg))
            .remove(0)
            .orbits
            .remove(0)
    }

    /// The analysis of three images of the made-up object 3.
    fn analysis() -> Analysis {
        let orbit = orbit(3, 100.0);
        Analysis {
            images: [(0, 0), (2, 20), (4, 40)]
                .map(|(index, second)| measured(index, second, &orbit))
                .to_vec(),
        }
    }

    fn searched(analysis: &Analysis, settings: &Settings) -> Search {
        match identify(analysis, settings) {
            Some(Identification::Searched(search)) => search,
            other => panic!("not searched: {other:?}"),
        }
    }

    #[test]
    fn names_the_object_of_the_streaks_and_says_where_the_catalogue_puts_it() {
        let text = [elements(5, 130.0), elements(3, 100.0)].concat();
        let records = Records::with("2030-01-02.tle", &text);
        let analysis = analysis();

        let search = searched(&analysis, &records.settings());

        assert_eq!(search.day, Day::of(time(0)));
        let matched = search.matched().unwrap();
        assert_eq!(matched.number, 3);
        assert!(matched.position_arcmin < 0.01, "{matched:?}");
        assert!(matched.motion_percent < 0.01, "{matched:?}");
        assert_eq!(search.places.len(), 3);
        for (place, image) in search.places.iter().zip(&analysis.images) {
            assert_eq!(place.index, image.index);
            let streak = image.streak.unwrap();
            for (got, want) in place.ends.iter().zip([streak.start, streak.end]) {
                assert!(
                    (got[0] - want[0]).hypot(got[1] - want[1]) < 0.01,
                    "{got:?} is not {want:?}"
                );
            }
        }
    }

    #[test]
    fn an_object_that_is_not_in_the_records_is_unknown() {
        let records = Records::with("2030-01-02.tle", &elements(4, 100.5));

        let search = searched(&analysis(), &records.settings());

        assert!(search.matched().is_none());
        assert_eq!(search.candidates.len(), 1);
        assert_eq!(search.places, []);
    }

    // Each streak is moved 100 pixels, which is 6 arcminutes.
    #[rstest]
    #[case::the_usual_limit(5.0, false)]
    #[case::a_wider_limit(10.0, true)]
    fn keeps_to_the_limits_of_the_settings(#[case] arcmin: f64, #[case] matched: bool) {
        let records = Records::with("2030-01-02.tle", &elements(3, 100.0));
        let mut analysis = analysis();
        for image in &mut analysis.images {
            let streak = image.streak.as_mut().unwrap();
            streak.start[1] += 100.0;
            streak.end[1] += 100.0;
        }
        let settings = Settings {
            match_arcmin: arcmin,
            ..records.settings()
        };

        let search = searched(&analysis, &settings);

        assert!((search.candidates[0].position_arcmin - 6.0).abs() < 0.05);
        assert_eq!(search.matched().is_some(), matched);
    }

    #[rstest]
    #[case::none(None)]
    #[case::of_another_day(Some("2030-01-01.tle"))]
    fn says_when_no_records_of_the_day_are_saved(#[case] saved: Option<&str>) {
        let records = saved.map_or_else(Records::new, |name| {
            Records::with(name, &elements(3, 100.0))
        });

        let found = identify(&analysis(), &records.settings());

        assert!(
            matches!(found, Some(Identification::NoCatalogue(day)) if day == Day::of(time(0))),
            "{found:?}"
        );
    }

    #[test]
    fn has_nothing_to_compare_without_a_streak() {
        let mut analysis = analysis();
        for image in &mut analysis.images {
            image.streak = None;
        }

        let found = identify(&analysis, &Records::new().settings());

        assert!(found.is_none(), "{found:?}");
    }

    #[test]
    fn damaged_records_are_named_with_their_day() {
        let records = Records::with("2030-01-02.tle", "damaged");

        let found = identify(&analysis(), &records.settings());

        assert!(
            matches!(
                &found,
                Some(Identification::BadCatalogue(day, error))
                    if *day == Day::of(time(0)) && error.code() == ErrorCode::BadCache
            ),
            "{found:?}"
        );
    }

    #[test]
    fn sights_each_end_that_is_on_its_image_at_its_time() {
        let mut analysis = analysis();
        analysis.images.truncate(1);
        // The line starts off the left edge.
        analysis.images[0].streak = Some(Streak {
            start: [-50.0, 100.0],
            end: [100.0, 120.0],
            strength: 3.0,
        });

        let seen = sightings(&analysis);

        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].time, time(10));
        let shot = analysis.images[0].shot.as_ref().unwrap();
        let sky = shot.wcs.pixel_to_sky(100.0, 120.0);
        assert_eq!(seen[0].direction, direction(sky.ra_deg, sky.dec_deg));
        assert_eq!(seen[0].observer_km, observer(shot, time(10)));
    }

    #[test]
    fn looks_from_the_site_of_the_image() {
        let analysis = analysis();
        let shot = analysis.images[0].shot.as_ref().unwrap();

        // The site of the made-up header.
        assert_eq!(
            observer(shot, time(0)),
            site_km(10.5, 20.25, 300.0, time(0))
        );
    }

    #[test]
    fn sights_the_start_and_then_the_end_of_each_line() {
        let seen = sightings(&analysis());

        let times: Vec<_> = seen.iter().map(|sighting| sighting.time).collect();
        assert_eq!(times, [0, 10, 20, 30, 40, 50].map(time));
    }
}
