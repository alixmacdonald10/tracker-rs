//! Which images belong together. It uses the site, the time and where the telescope points,
//! never the object name or the header orbit.

use std::path::PathBuf;

use satkit::Instant;
use tracker_image::{Image, Site, SkyPosition};

/// Images from sites this close, in latitude and longitude, are from one telescope.
const SITE_TOLERANCE_DEG: f64 = 0.01;
/// The longest pause between two images of a group.
const MAX_PAUSE_S: f64 = 60.0;
/// Header times are rounded, so a pause can seem a little below zero.
const CLOCK_SLACK_S: f64 = 1.0;

/// What grouping needs to know about one image file.
#[derive(Debug, Clone)]
pub struct ImageFile {
    pub path: PathBuf,
    pub site: Site,
    /// The start of the exposure (UTC).
    pub start: Instant,
    pub exposure_s: f64,
    /// Where the middle of the image points.
    pub centre: SkyPosition,
    /// The shorter side of the image on the sky.
    pub field_deg: f64,
}

impl ImageFile {
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // An image side is small.
    pub fn new(path: PathBuf, image: &Image) -> Self {
        let (right, top) = ((image.width - 1) as f64, (image.height - 1) as f64);
        let sky = |x, y| image.wcs.pixel_to_sky(x, y);
        let across = sky(0.0, top / 2.0).separation_deg(sky(right, top / 2.0));
        let up = sky(right / 2.0, 0.0).separation_deg(sky(right / 2.0, top));
        Self {
            path,
            site: image.site,
            start: image.start,
            exposure_s: image.exposure_s,
            centre: sky(right / 2.0, top / 2.0),
            field_deg: across.min(up),
        }
    }
}

/// Images of one object, in time order.
pub type Group = Vec<ImageFile>;

/// Puts each image with the images taken just before it, from the same site and pointing the
/// same way. The groups are in the order of their first image.
#[must_use]
pub fn group(mut images: Vec<ImageFile>) -> Vec<Group> {
    images.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.path.cmp(&b.path)));
    let mut groups: Vec<Group> = Vec::new();
    for image in images {
        let apart = |group: &Group| {
            group.last().map_or(f64::INFINITY, |last| {
                last.centre.separation_deg(image.centre)
            })
        };
        let nearest = groups
            .iter_mut()
            .filter(|group| group.last().is_some_and(|last| follows(last, &image)))
            .min_by(|a, b| apart(a).total_cmp(&apart(b)));
        match nearest {
            Some(group) => group.push(image),
            None => groups.push(vec![image]),
        }
    }
    groups
}

/// Whether `next` continues a group that ends with `last`. The two fields must overlap by half.
fn follows(last: &ImageFile, next: &ImageFile) -> bool {
    let pause = next.start.as_unixtime() - last.start.as_unixtime() - last.exposure_s;
    let north = next.site.latitude_deg - last.site.latitude_deg;
    let east =
        (next.site.longitude_deg - last.site.longitude_deg + 180.0).rem_euclid(360.0) - 180.0;
    // A copy of a file starts at the same time as its original.
    next.start > last.start
        && (-CLOCK_SLACK_S..=MAX_PAUSE_S).contains(&pause)
        && north.abs() <= SITE_TOLERANCE_DEG
        && east.abs() <= SITE_TOLERANCE_DEG
        && last.centre.separation_deg(next.centre) <= last.field_deg.min(next.field_deg) / 2.0
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// An image of 10 s that starts `second` seconds into a made-up minute.
    fn taken(name: &str, second: u32) -> ImageFile {
        let start = format!("2030-01-02T03:{:02}:{:02}Z", second / 60, second % 60);
        ImageFile {
            path: name.into(),
            site: Site {
                latitude_deg: 10.0,
                longitude_deg: 20.0,
                altitude_m: 300.0,
            },
            start: Instant::from_rfc3339(&start).unwrap(),
            exposure_s: 10.0,
            centre: SkyPosition {
                ra_deg: 150.0,
                dec_deg: 0.0,
            },
            field_deg: 1.0,
        }
    }

    fn names(groups: &[Group]) -> Vec<Vec<&str>> {
        groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|image| image.path.to_str().unwrap())
                    .collect()
            })
            .collect()
    }

    /// `b` is taken 5 s after `a` ends, and `change` alters only `b`.
    #[rstest]
    #[case::nothing_differs(|_: &mut ImageFile| {}, true)]
    #[case::latitude_near(|b: &mut ImageFile| b.site.latitude_deg += 0.009, true)]
    #[case::latitude_far(|b: &mut ImageFile| b.site.latitude_deg += 0.011, false)]
    #[case::latitude_far_south(|b: &mut ImageFile| b.site.latitude_deg -= 0.011, false)]
    #[case::longitude_near(|b: &mut ImageFile| b.site.longitude_deg -= 0.009, true)]
    #[case::longitude_far(|b: &mut ImageFile| b.site.longitude_deg += 0.011, false)]
    #[case::longitude_far_west(|b: &mut ImageFile| b.site.longitude_deg -= 0.011, false)]
    #[case::pointing_overlaps(|b: &mut ImageFile| b.centre.ra_deg += 0.49, true)]
    #[case::pointing_elsewhere(|b: &mut ImageFile| b.centre.ra_deg += 0.51, false)]
    #[case::the_smaller_field_decides(
        |b: &mut ImageFile| { b.centre.dec_deg += 0.3; b.field_deg = 0.5; },
        false
    )]
    fn joins_by_site_and_pointing(#[case] change: fn(&mut ImageFile), #[case] same_group: bool) {
        let a = taken("a", 0);
        let mut b = taken("b", 15);
        change(&mut b);

        assert_eq!(group(vec![a, b]).len(), if same_group { 1 } else { 2 });
    }

    #[rstest]
    #[case::at_once(10, true)]
    #[case::after_a_pause(70, true)]
    #[case::too_late(71, false)]
    #[case::clock_rounding(9, true)]
    #[case::the_exposures_overlap(8, false)]
    #[case::the_same_time_twice(0, false)]
    fn joins_by_time(#[case] second: u32, #[case] same_group: bool) {
        let groups = group(vec![taken("a", 0), taken("b", second)]);

        assert_eq!(groups.len(), if same_group { 1 } else { 2 });
    }

    #[test]
    fn the_longitude_wraps_at_180_degrees() {
        let mut a = taken("a", 0);
        a.site.longitude_deg = 179.999;
        let mut b = taken("b", 15);
        b.site.longitude_deg = -180.0;

        assert_eq!(group(vec![a, b]).len(), 1);
    }

    #[test]
    fn images_are_in_time_order_whatever_the_input_order() {
        // The names are not in time order, as camera file names need not be.
        let later = [taken("a", 600), taken("b", 615)];
        let earlier = [
            taken("e", 30),
            taken("f", 0),
            taken("d", 15),
            taken("c", 45),
        ];
        let images = later.into_iter().chain(earlier).collect();

        assert_eq!(
            names(&group(images)),
            [vec!["f", "d", "e", "c"], vec!["a", "b"]]
        );
    }

    #[test]
    fn two_telescopes_at_the_same_time_keep_their_own_groups() {
        let south = |name, second| {
            let mut image = taken(name, second);
            image.site.latitude_deg = -30.0;
            image
        };
        let images = vec![
            taken("a1", 0),
            south("b1", 1),
            taken("a2", 15),
            south("b2", 16),
            taken("a3", 30),
            south("b3", 31),
        ];

        assert_eq!(
            names(&group(images)),
            [vec!["a1", "a2", "a3"], vec!["b1", "b2", "b3"]]
        );
    }

    #[test]
    fn an_image_that_could_join_two_groups_takes_the_nearest_pointing() {
        let pointing = |name, second, ra_deg| {
            let mut image = taken(name, second);
            image.centre.ra_deg = ra_deg;
            image
        };
        // `far` and `near` overlap in time, so they are two groups.
        let images = vec![
            pointing("far", 0, 150.0),
            pointing("near", 1, 150.6),
            pointing("next", 15, 150.4),
        ];

        assert_eq!(names(&group(images)), [vec!["far"], vec!["near", "next"]]);
    }

    #[test]
    fn a_copy_of_a_short_exposure_does_not_join_its_original() {
        let mut a = taken("a", 0);
        a.exposure_s = 0.5;
        let mut copy = a.clone();
        copy.path = "copy".into();

        assert_eq!(group(vec![a, copy]).len(), 2);
    }

    #[test]
    fn images_that_start_together_are_in_path_order() {
        let south = |name| {
            let mut image = taken(name, 0);
            image.site.latitude_deg = -30.0;
            image
        };

        assert_eq!(
            names(&group(vec![south("b"), taken("a", 0)])),
            [vec!["a"], vec!["b"]]
        );
    }

    #[test]
    fn a_long_run_stays_one_group() {
        // The last image is more than a minute after the first one.
        let run = vec![taken("a", 0), taken("b", 50), taken("c", 100)];

        assert_eq!(group(run).len(), 1);
    }

    #[test]
    fn the_pause_uses_the_exposure_of_the_earlier_image() {
        let mut a = taken("a", 0);
        a.exposure_s = 30.0;
        let mut b = taken("b", 80);
        b.exposure_s = 5.0;

        assert_eq!(group(vec![a, b]).len(), 1);
    }

    #[test]
    fn the_smaller_field_of_the_earlier_image_decides() {
        let mut a = taken("a", 0);
        a.field_deg = 0.5;
        let mut b = taken("b", 15);
        b.centre.dec_deg += 0.3;

        assert_eq!(group(vec![a, b]).len(), 2);
    }

    #[test]
    fn the_nearest_group_is_judged_by_its_last_image() {
        let pointing = |name, second, ra_deg| {
            let mut image = taken(name, second);
            image.centre.ra_deg = ra_deg;
            image
        };
        let images = vec![
            pointing("x1", 0, 150.0),
            pointing("y1", 1, 150.9),
            pointing("x2", 15, 150.4),
            // Nearer to `x2` than to `y1`, and nearer to `y1` than to `x1`.
            pointing("next", 30, 150.6),
        ];

        assert_eq!(
            names(&group(images)),
            [vec!["x1", "x2", "next"], vec!["y1"]]
        );
    }

    #[test]
    fn no_images_make_no_groups() {
        assert!(group(Vec::new()).is_empty());
    }
}
