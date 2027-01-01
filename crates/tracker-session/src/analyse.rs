//! Finds the streaks of a group: the model finds boxes, the boxes that move steadily are the
//! object, and a line fit measures each of its streaks.

use std::{panic, thread};

use tracker_image::{
    DetectError, Detection, Detector, Image, Seed, Site, SkyPosition, Streak, Wcs,
};
use tracker_orbit::Instant;

use crate::{
    AnalyseError, ImageFile, Model, Settings,
    track::{self, Candidate, View},
};

// TODO: use a 4th image and later ones. It needs real groups with more than 3.
/// The images that an analysis measures.
pub const IMAGES_USED: usize = 3;
/// The side of the picture that the model reads.
const MODEL_SIDE: f64 = 640.0;
/// A box nearer than this to the edge can show only a part of a line.
const EDGE_PX: f64 = 6.0;
/// A line in a box that stands less than this many noises above the sky is not there.
const WEAKEST_BOXED: f64 = 0.5;
/// With no box, a line must stand higher to be taken as there.
const WEAKEST_FILLED: f64 = 1.0;
/// How far apart the places are that are tried beside the expected one. One fit reads this far
/// to each side.
const BESIDE_PX: f64 = 10.0;
/// The part of the expected length that a line beside the expected place can differ by.
const LENGTH_BESIDE: f64 = 0.2;

/// Where and when an image was taken, and where its pixels are on the sky.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub site: Site,
    /// The start of the exposure (UTC).
    pub start: Instant,
    pub exposure_s: f64,
    pub wcs: Wcs,
}

impl Shot {
    #[must_use]
    pub fn of(image: &Image) -> Self {
        Self {
            site: image.site,
            start: image.start,
            exposure_s: image.exposure_s,
            wcs: image.wcs.clone(),
        }
    }
}

/// What the analysis says about one image.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// The place of the image in its group, counted from 0.
    pub index: usize,
    pub width: usize,
    pub height: usize,
    /// The box of the object. `None` when the model did not find it here.
    pub detection: Option<Detection>,
    /// The measured line of the object. `None` when there is none to measure.
    pub streak: Option<Streak>,
    /// `None` only for a result that is not from a file.
    pub shot: Option<Shot>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// The images that were measured, in time order.
    pub images: Vec<Measured>,
}

impl Analysis {
    /// The number of images with a measured streak. It is 0 or at least 2.
    #[must_use]
    pub fn streaks(&self) -> usize {
        self.images
            .iter()
            .filter(|image| image.streak.is_some())
            .count()
    }
}

/// The places in a group of `count` images that an analysis uses: the first, the middle and
/// the last, because the longest time between them says the most about the orbit.
#[must_use]
pub fn images_used(count: usize) -> Option<[usize; IMAGES_USED]> {
    (count >= IMAGES_USED).then(|| [0, count / 2, count - 1])
}

/// Finds and measures the streaks of one object in `group`.
///
/// # Errors
/// Returns an [`AnalyseError`] when the group is too small, the model cannot be used, or an
/// image cannot be read any more.
pub fn analyse(
    group: &[ImageFile],
    settings: &Settings,
    model: &Model,
) -> Result<Analysis, AnalyseError> {
    let used = images_used(group.len()).ok_or(AnalyseError::TooFewImages)?;
    let unusable = |cause| AnalyseError::Model {
        path: settings.model.clone(),
        cause,
    };
    let detector = model.load(&settings.model).map_err(unusable)?;

    let mut images = Vec::with_capacity(used.len());
    for index in used {
        let image = Image::open(&group[index].path).map_err(|cause| AnalyseError::Image {
            number: index + 1,
            cause,
        })?;
        images.push((index, image));
    }
    let boxes = detect_all(&detector, &images, settings.confidence).map_err(unusable)?;
    Ok(measure(&images, &boxes))
}

/// The boxes of each image, in the order of `images`. The model reads them all at the same time.
fn detect_all(
    detector: &Detector,
    images: &[(usize, Image)],
    confidence: f64,
) -> Result<Vec<Vec<Detection>>, DetectError> {
    thread::scope(|scope| {
        let runs: Vec<_> = images
            .iter()
            .map(|(_, image)| {
                scope.spawn(move || {
                    detector.detect(image.width, image.height, &image.pixels, confidence)
                })
            })
            .collect();
        runs.into_iter()
            .map(|run| run.join().unwrap_or_else(|stop| panic::resume_unwind(stop)))
            .collect()
    })
}

/// Picks the boxes of the moving object and measures its streak in each image. In an image
/// with no box, it looks where the motion says the object is.
fn measure(images: &[(usize, Image)], boxes: &[Vec<Detection>]) -> Analysis {
    let mut measured: Vec<Measured> = images
        .iter()
        .map(|(index, image)| Measured {
            index: *index,
            width: image.width,
            height: image.height,
            detection: None,
            streak: None,
            shot: Some(Shot::of(image)),
        })
        .collect();
    let nothing = Analysis {
        images: measured.clone(),
    };

    let Some(origin) = images.first().map(|(_, image)| centre_of(image)) else {
        return nothing;
    };
    let Some(views) = images
        .iter()
        .zip(boxes)
        .map(|((_, image), boxes)| view(image, boxes, &images[0].1, origin))
        .collect::<Option<Vec<_>>>()
    else {
        return nothing;
    };
    let Some(track) = track::find(&views) else {
        return nothing;
    };

    for (at, ((_, image), result)) in images.iter().zip(&mut measured).enumerate() {
        let view = &views[at];
        let line = track.line(view);
        result.detection = track.picks[at].map(|pick| boxes[at][pick]);
        // The motion, not the box, says where the middle is: a box at the edge can show only a
        // part of the line, and an image can have no box.
        let sky = origin.at_offset(track.place(view.time_s));
        result.streak = image.wcs.sky_to_pixel(sky).and_then(|middle| {
            let seed = Seed {
                middle,
                angle_rad: line[1].atan2(line[0]),
                length: line[0].hypot(line[1]),
            };
            let in_a_box = result.detection.is_some();
            let weakest = if in_a_box {
                WEAKEST_BOXED
            } else {
                WEAKEST_FILLED
            };
            let slack = track::SLACK * view.model_px;
            // With no box to speak for it, a line must also be where the motion says, because
            // stars in a row can look like one.
            let wanted = |streak: &Streak| {
                streak.strength >= weakest
                    && (in_a_box || is_near(streak, middle, line, image, slack))
            };
            // Beside the expected place only when nothing is at it, so that a brighter line
            // beside is not taken.
            Streak::fit(&image.pixels, image.width, seed)
                .filter(wanted)
                .or_else(|| fit_beside(image, seed, slack, wanted))
        });
    }
    let analysis = Analysis { images: measured };
    // One streak alone shows no motion, so it can be anything.
    if analysis.streaks() < 2 {
        return nothing;
    }
    analysis
}

/// The strongest line beside the expected place that is `wanted`, as far as `reach` pixels to
/// each side. A box is only as exact as the picture that the model reads, so on a large image
/// the line can be farther from there than one fit looks.
fn fit_beside(
    image: &Image,
    seed: Seed,
    reach: f64,
    wanted: impl Fn(&Streak) -> bool,
) -> Option<Streak> {
    let [column, row] = seed.middle;
    let (sin, cos) = seed.angle_rad.sin_cos();
    #[allow(clippy::cast_possible_truncation)] // A reach is a few boxes at most.
    let steps = (reach / BESIDE_PX) as i32;
    (1..=steps)
        .flat_map(|step| [-step, step])
        .filter_map(|step| {
            let aside = f64::from(step) * BESIDE_PX;
            let middle = [column - sin * aside, row + cos * aside];
            Streak::fit(&image.pixels, image.width, Seed { middle, ..seed })
        })
        // The motion says how long the line is, and a star fits as a shorter one.
        .filter(|streak| {
            let [run, rise] = [0, 1].map(|axis| streak.end[axis] - streak.start[axis]);
            (run.hypot(rise) / seed.length - 1.0).abs() <= LENGTH_BESIDE
        })
        .filter(wanted)
        .max_by(|a, b| a.strength.total_cmp(&b.strength))
}

/// Whether each end of `streak` that is on the image is within `slack` pixels of an end of the
/// expected `line` about `middle`. At least one end must be on the image.
fn is_near(streak: &Streak, middle: [f64; 2], line: [f64; 2], image: &Image, slack: f64) -> bool {
    let ends = streak.ends(image.width, image.height);
    let near = ends.iter().zip([-0.5, 0.5]).all(|(end, side)| {
        end.is_none_or(|end| {
            let expected = [0, 1].map(|axis| middle[axis] + side * line[axis]);
            (end[0] - expected[0]).hypot(end[1] - expected[1]) <= slack
        })
    });
    near && ends.iter().any(Option::is_some)
}

/// What the motion search needs to know about one image.
#[allow(clippy::cast_precision_loss)] // An image side is small.
fn view(image: &Image, boxes: &[Detection], first: &Image, origin: SkyPosition) -> Option<View> {
    let (right, bottom) = ((image.width - 1) as f64, (image.height - 1) as f64);
    let scale = image.wcs.scale_at([right / 2.0, bottom / 2.0], origin)?;
    let model_px = image.width.max(image.height) as f64 / MODEL_SIDE;
    // A box is only as exact as the picture that the model reads.
    let margin = EDGE_PX.max(track::SLACK * model_px);
    let boxes = boxes
        .iter()
        .map(|found| {
            let [column, row] = found.middle();
            let at = image.wcs.pixel_to_sky(column, row).offset_from(origin)?;
            Some(Candidate {
                at,
                size_px: found.size(),
                touches: [
                    [found.left <= margin, found.right >= right - margin],
                    [found.top <= margin, found.bottom >= bottom - margin],
                ],
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let start_s = image.start.as_unixtime() - first.start.as_unixtime();
    Some(View {
        time_s: start_s + image.exposure_s / 2.0,
        exposure_s: image.exposure_s,
        scale,
        model_px,
        boxes,
    })
}

#[allow(clippy::cast_precision_loss)] // An image side is small.
fn centre_of(image: &Image) -> SkyPosition {
    image.wcs.pixel_to_sky(
        (image.width - 1) as f64 / 2.0,
        (image.height - 1) as f64 / 2.0,
    )
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use rstest::rstest;

    use super::*;
    use crate::{made_up_fits::fits_bytes, made_up_model, temporary_folder::TempFolder};

    const WIDTH: usize = 640;
    const HEIGHT: usize = 480;
    /// The line that the object draws in one image, in pixels.
    const LINE: [f64; 2] = [40.0, 30.0];
    /// The middle of the line in each image, 20 s apart at 2 lengths of line each time.
    const MIDDLES: [[f64; 2]; 3] = [[180.0, 150.0], [260.0, 210.0], [340.0, 270.0]];

    /// A made-up image, `second` seconds after a time, with a line about each of `middles`.
    /// `point` moves the pointing of the telescope by that many columns.
    fn image(second: u32, middles: &[[f64; 2]], point: f64) -> Image {
        drawn(second, middles, [point, 0.0], LINE)
    }

    /// An image with a line of `line` columns and rows about each of `middles`, and the
    /// pointing moved by `point` columns and rows.
    fn drawn(second: u32, middles: &[[f64; 2]], point: [f64; 2], line: [f64; 2]) -> Image {
        painted(second, middles, point, line, 120.0)
    }

    /// The same, with a line that is `bright` above the sky.
    fn painted(
        second: u32,
        middles: &[[f64; 2]],
        point: [f64; 2],
        line: [f64; 2],
        bright: f64,
    ) -> Image {
        sized([WIDTH, HEIGHT], second, middles, point, line, bright)
    }

    /// The same, in an image of another size.
    fn sized(
        size: [usize; 2],
        second: u32,
        middles: &[[f64; 2]],
        point: [f64; 2],
        line: [f64; 2],
        bright: f64,
    ) -> Image {
        let length = line[0].hypot(line[1]);
        let date = format!("2030-01-02T03:04:{second:02}");
        // The reference pixel moves against the pointing, so the sky stays where it is.
        let reference = [320.0 - point[0], 240.0 - point[1]];
        let bytes = fits_bytes(size, &date, reference, |column, row| {
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = (column as f64 + point[0], row as f64 + point[1]);
            // A sky with a fixed pattern as its noise.
            let mut value =
                1000.0 + f64::from(u32::try_from((column * 7 + row * 13) % 23).unwrap());
            for [middle_x, middle_y] in middles {
                let (right, down) = (x - middle_x, y - middle_y);
                let along = (right * line[0] + down * line[1]) / length;
                let across = (down * line[0] - right * line[1]) / length;
                if along.abs() <= length / 2.0 {
                    value += bright * (-across * across / 2.0).exp();
                }
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let value = value.round() as u16;
            value
        });
        Image::read(Cursor::new(bytes)).unwrap()
    }

    /// The three images of the object, at places 2, 5 and 7 of their group.
    fn images() -> Vec<(usize, Image)> {
        [(2, 0), (5, 20), (7, 40)]
            .into_iter()
            .zip(MIDDLES)
            .map(|((index, second), middle)| (index, image(second, &[middle], 0.0)))
            .collect()
    }

    /// The box that the model draws round the line with this middle.
    fn found([x, y]: [f64; 2]) -> Detection {
        Detection {
            left: x - 23.0,
            top: y - 18.0,
            right: x + 23.0,
            bottom: y + 18.0,
            confidence: 0.8,
        }
    }

    fn boxes() -> Vec<Vec<Detection>> {
        MIDDLES.map(|middle| vec![found(middle)]).to_vec()
    }

    /// Whether `streak` is the line with this middle, from its start to its end.
    fn is_line(streak: Option<Streak>, [x, y]: [f64; 2]) -> bool {
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0;
        streak.is_some_and(|streak| {
            near(streak.start, [x - 20.0, y - 15.0]) && near(streak.end, [x + 20.0, y + 15.0])
        })
    }

    // A box is placed with the size of its own image, so boxes in the wrong order show.
    #[test]
    fn gives_each_image_its_own_boxes() {
        let folder = TempFolder::new();
        let path = folder.0.join("made-up.onnx");
        let answer = [320.0, 320.0, 46.0, 36.0, 0.9, 1.0];
        std::fs::write(&path, made_up_model::model_bytes(&[1, 1, 6], &answer)).unwrap();
        let detector = Detector::load(&path).unwrap();
        let images = [[640, 480], [1280, 960], [320, 240]]
            .map(|size| (0, sized(size, 0, &[], [0.0, 0.0], LINE, 0.0)));

        let boxes = detect_all(&detector, &images, 0.3).unwrap();

        let middles: Vec<[f64; 2]> = boxes.iter().map(|found| found[0].middle()).collect();
        assert_eq!(middles, [[319.5, 239.5], [639.5, 479.5], [159.5, 119.5]]);
    }

    #[test]
    fn measures_the_streak_in_each_image() {
        let analysis = measure(&images(), &boxes());

        assert_eq!(analysis.streaks(), 3);
        for (measured, (index, middle)) in analysis
            .images
            .iter()
            .zip([2, 5, 7].into_iter().zip(MIDDLES))
        {
            assert_eq!(measured.index, index);
            assert_eq!((measured.width, measured.height), (WIDTH, HEIGHT));
            assert_eq!(measured.detection, Some(found(middle)));
            assert!(is_line(measured.streak, middle), "{measured:?}");
            let shot = measured.shot.as_ref().unwrap();
            let image = &images()
                .remove(usize::from(index > 2) + usize::from(index > 5))
                .1;
            assert_eq!((shot.start, shot.exposure_s), (image.start, 10.0));
            assert_eq!((shot.site, &shot.wcs), (image.site, &image.wcs));
        }
    }

    #[test]
    fn leaves_out_a_box_that_does_not_move_with_the_others() {
        let mut boxes = boxes();
        boxes[1].insert(0, found([500.0, 100.0]));

        let analysis = measure(&images(), &boxes);

        assert_eq!(analysis.images[1].detection, Some(found(MIDDLES[1])));
        assert_eq!(analysis.streaks(), 3);
    }

    #[rstest]
    #[case::the_first(0)]
    #[case::the_middle(1)]
    #[case::the_last(2)]
    fn measures_a_streak_that_the_model_missed(#[case] missed: usize) {
        let mut boxes = boxes();
        boxes[missed].clear();

        let analysis = measure(&images(), &boxes);

        let image = &analysis.images[missed];
        assert_eq!(image.detection, None);
        assert!(is_line(image.streak, MIDDLES[missed]), "{image:?}");
        assert_eq!(analysis.streaks(), 3);
    }

    #[test]
    fn does_not_fill_in_a_streak_that_is_not_there() {
        let mut images = images();
        images[1].1 = image(20, &[], 0.0);
        let mut boxes = boxes();
        boxes[1].clear();

        let analysis = measure(&images, &boxes);

        assert_eq!(analysis.images[1].streak, None);
        assert_eq!(analysis.streaks(), 2);
    }

    #[rstest]
    // The picture is 640 wide, so the model reads it as it is and the slack is 5 pixels.
    #[case::where_the_motion_says(3.0, false, true)]
    #[case::beside_it(9.0, false, false)]
    #[case::beside_it_in_its_box(9.0, true, true)]
    fn fills_in_only_a_line_that_is_where_the_motion_says(
        #[case] aside: f64,
        #[case] boxed: bool,
        #[case] measured: bool,
    ) {
        let [x, y] = MIDDLES[1];
        // `aside` pixels across the line.
        let moved = [x - 0.6 * aside, y + 0.8 * aside];
        let mut images = images();
        images[1].1 = image(20, &[moved], 0.0);
        let mut boxes = boxes();
        if !boxed {
            boxes[1].clear();
        }

        let analysis = measure(&images, &boxes);

        assert_eq!(
            analysis.images[1].streak.is_some(),
            measured,
            "{analysis:?}"
        );
    }

    #[rstest]
    // A line 15 above the sky stands about 0.7 noises high, and one 27 above about 1.4.
    #[case::faint_with_its_box(15.0, true, Some((0.5, 1.0)))]
    #[case::faint_with_no_box(15.0, false, None)]
    #[case::clearer_with_no_box(27.0, false, Some((1.0, 2.0)))]
    #[case::too_faint_even_in_its_box(9.0, true, None)]
    fn a_faint_line_needs_a_box(
        #[case] bright: f64,
        #[case] boxed: bool,
        #[case] strength: Option<(f64, f64)>,
    ) {
        let mut images = images();
        images[1].1 = painted(20, &[MIDDLES[1]], [0.0, 0.0], LINE, bright);
        let mut boxes = boxes();
        if !boxed {
            boxes[1].clear();
        }

        let analysis = measure(&images, &boxes);

        let got = analysis.images[1].streak.map(|streak| streak.strength);
        assert_eq!(got.is_some(), strength.is_some(), "{got:?}");
        if let (Some(got), Some((low, high))) = (got, strength) {
            assert!((low..high).contains(&got), "{got}");
        }
    }

    #[test]
    fn one_line_alone_is_no_streak() {
        let mut images = images();
        images[0].1 = image(0, &[], 0.0);
        images[1].1 = image(20, &[], 0.0);

        let analysis = measure(&images, &boxes());

        assert_eq!(analysis.streaks(), 0);
        assert!(
            analysis
                .images
                .iter()
                .all(|image| image.detection.is_none())
        );
    }

    #[rstest]
    #[case::inside([100.0, 100.0], [100.0, 100.0], true)]
    #[case::each_end_a_little_off([104.0, 100.0], [100.0, 100.0], true)]
    #[case::each_end_too_far_off([106.0, 100.0], [100.0, 100.0], false)]
    #[case::the_end_off_the_image_does_not_count([630.0, 100.0], [630.0, 100.0], true)]
    #[case::no_end_on_the_image([900.0, 100.0], [900.0, 100.0], false)]
    fn a_line_is_near_when_the_ends_that_are_on_the_image_are(
        #[case] got: [f64; 2],
        #[case] expected: [f64; 2],
        #[case] near: bool,
    ) {
        let streak = Streak {
            start: [got[0] - 20.0, got[1] - 15.0],
            end: [got[0] + 20.0, got[1] + 15.0],
            strength: 3.0,
        };
        let image = image(0, &[], 0.0);

        assert_eq!(is_near(&streak, expected, LINE, &image, 5.0), near);
    }

    #[rstest]
    #[case::away_from_the_edges([100.0, 100.0, 200.0, 200.0], false)]
    #[case::at_the_left([6.0, 100.0, 200.0, 200.0], true)]
    #[case::near_the_left([6.5, 100.0, 200.0, 200.0], false)]
    #[case::at_the_top([100.0, 6.0, 200.0, 200.0], true)]
    #[case::near_the_top([100.0, 6.5, 200.0, 200.0], false)]
    #[case::at_the_right([100.0, 100.0, 633.0, 200.0], true)]
    #[case::near_the_right([100.0, 100.0, 632.5, 200.0], false)]
    #[case::at_the_bottom([100.0, 100.0, 200.0, 473.0], true)]
    #[case::near_the_bottom([100.0, 100.0, 200.0, 472.5], false)]
    fn knows_a_box_at_the_edge(#[case] edges: [f64; 4], #[case] at_edge: bool) {
        let first = image(0, &[], 0.0);
        let [left, top, right, bottom] = edges;
        let found = Detection {
            left,
            top,
            right,
            bottom,
            confidence: 0.8,
        };

        let view = view(&first, &[found], &first, centre_of(&first)).unwrap();

        assert_eq!(view.boxes[0].at_edge(), at_edge);
    }

    #[rstest]
    // 2560 by 480 pixels: a box is exact to about 20 of them.
    #[case::at_the_left([20.0, 100.0, 120.0, 200.0], true)]
    #[case::inside_the_left([21.0, 100.0, 121.0, 200.0], false)]
    #[case::at_the_top([100.0, 20.0, 200.0, 120.0], true)]
    #[case::inside_the_top([100.0, 21.0, 200.0, 121.0], false)]
    #[case::at_the_right([100.0, 100.0, 2539.0, 200.0], true)]
    #[case::inside_the_right([100.0, 100.0, 2538.0, 200.0], false)]
    #[case::at_the_bottom([100.0, 100.0, 200.0, 459.0], true)]
    #[case::inside_the_bottom([100.0, 100.0, 200.0, 458.0], false)]
    fn the_edge_is_wider_on_a_large_image(#[case] edges: [f64; 4], #[case] at_edge: bool) {
        let first = sized([2560, HEIGHT], 0, &[], [0.0, 0.0], LINE, 0.0);
        let [left, top, right, bottom] = edges;
        let found = Detection {
            left,
            top,
            right,
            bottom,
            confidence: 0.8,
        };

        let view = view(&first, &[found], &first, centre_of(&first)).unwrap();

        assert_eq!(view.boxes[0].at_edge(), at_edge);
    }

    #[test]
    fn takes_the_time_and_the_scale_from_the_image() {
        let first = image(5, &[], 0.0);
        let later = image(25, &[], 0.0);

        let view = view(&later, &[], &first, centre_of(&first)).unwrap();

        // The middle of an exposure of 10 s that starts 20 s after the first one.
        assert!((view.time_s - 25.0).abs() < 1e-6, "{view:?}");
        assert!((view.exposure_s - 10.0).abs() < f64::EPSILON);
        // The longer side is 640, so the model reads the image at its own size.
        assert!((view.model_px - 1.0).abs() < f64::EPSILON);
    }

    /// `middle`, moved `aside` pixels to the side of `LINE`.
    fn beside([x, y]: [f64; 2], aside: f64) -> [f64; 2] {
        [x - 0.6 * aside, y + 0.8 * aside]
    }

    /// Three images of `width` columns, with lines drawn at `drawn` places in the middle one
    /// and as bright as given.
    fn with_middle(width: usize, drawn: &[([f64; 2], f64)]) -> Vec<(usize, Image)> {
        let size = [width, HEIGHT];
        let still = [0.0, 0.0];
        let first = sized(size, 0, &[MIDDLES[0]], still, LINE, 120.0);
        let mut middle = sized(size, 20, &[], still, LINE, 0.0);
        for &(at, bright) in drawn {
            let line = sized(size, 20, &[at], still, LINE, bright);
            for (pixel, painted) in middle.pixels.iter_mut().zip(line.pixels) {
                *pixel = (*pixel).max(painted);
            }
        }
        let last = sized(size, 40, &[MIDDLES[2]], still, LINE, 120.0);
        vec![(0, first), (1, middle), (2, last)]
    }

    // 2560 pixels wide, so one pixel of the picture that the model reads is 4 of these, and a
    // box can be 20 of them off.
    #[rstest]
    #[case::to_one_side(14.0)]
    #[case::to_the_other(-14.0)]
    #[case::far(22.0)]
    #[case::at_the_edge_of_the_first_look(11.0)]
    fn finds_the_line_beside_its_box_on_a_large_image(#[case] aside: f64) {
        let place = beside(MIDDLES[1], aside);
        let images = with_middle(2560, &[(place, 120.0)]);

        let analysis = measure(&images, &boxes());

        assert!(is_line(analysis.images[1].streak, place), "{analysis:?}");
        assert_eq!(analysis.streaks(), 3);
    }

    // The motion says how long the line is, so another length is another thing.
    #[rstest]
    #[case::as_long(1.0, true)]
    #[case::shorter(0.7, false)]
    #[case::longer(1.3, false)]
    fn takes_a_line_beside_only_when_it_is_about_as_long(#[case] part: f64, #[case] taken: bool) {
        let place = beside(MIDDLES[1], 14.0);
        let line = LINE.map(|side| side * part);
        let mut images = with_middle(2560, &[]);
        images[1].1 = sized([2560, HEIGHT], 20, &[place], [0.0, 0.0], line, 120.0);

        let analysis = measure(&images, &boxes());

        assert_eq!(analysis.images[1].streak.is_some(), taken, "{analysis:?}");
    }

    #[test]
    fn finds_a_line_beside_that_runs_off_the_image() {
        let expected = [2550.0, 240.0];
        let place = beside(expected, 14.0);
        let image = sized([2560, HEIGHT], 20, &[place], [0.0, 0.0], LINE, 120.0);
        let seed = Seed {
            middle: expected,
            angle_rad: LINE[1].atan2(LINE[0]),
            length: LINE[0].hypot(LINE[1]),
        };

        let streak = fit_beside(&image, seed, 20.0, |_| true).unwrap();

        let start = [place[0] - LINE[0] / 2.0, place[1] - LINE[1] / 2.0];
        assert!(
            (streak.start[0] - start[0]).hypot(streak.start[1] - start[1]) < 1.5,
            "{streak:?}"
        );
        assert_eq!(streak.ends(2560, HEIGHT)[1], None, "{streak:?}");
    }

    #[test]
    fn prefers_the_line_at_the_expected_place_to_a_brighter_one_beside_it() {
        let other = beside(MIDDLES[1], 20.0);
        let images = with_middle(2560, &[(MIDDLES[1], 40.0), (other, 400.0)]);

        let analysis = measure(&images, &boxes());

        let streak = analysis.images[1].streak;
        assert!(is_line(streak, MIDDLES[1]), "{analysis:?}");
    }

    // With no box, the line must still be where the motion says: within 20 pixels on a large
    // image.
    #[rstest]
    #[case::beside_the_expected_place(14.0, true)]
    #[case::beyond_what_the_motion_allows(30.0, false)]
    fn looks_beside_the_expected_place_with_no_box(#[case] aside: f64, #[case] taken: bool) {
        let place = beside(MIDDLES[1], aside);
        let images = with_middle(2560, &[(place, 120.0)]);
        let mut found = boxes();
        found[1].clear();

        let analysis = measure(&images, &found);

        let streak = analysis.images[1].streak;
        assert_eq!(is_line(streak, place), taken, "{analysis:?}");
        assert_eq!(streak.is_some(), taken, "{analysis:?}");
    }

    #[test]
    fn a_brighter_line_too_far_aside_does_not_hide_the_right_one() {
        let place = beside(MIDDLES[1], 14.0);
        let other = beside(MIDDLES[1], -28.0);
        let images = with_middle(2560, &[(place, 120.0), (other, 400.0)]);
        let mut found = boxes();
        found[1].clear();

        let analysis = measure(&images, &found);

        assert!(is_line(analysis.images[1].streak, place), "{analysis:?}");
    }

    // A small image has exact boxes, and noise beside a box is no line.
    #[rstest]
    #[case::a_small_image(WIDTH, 120.0)]
    #[case::nothing_there(2560, 0.0)]
    fn does_not_take_a_line_from_farther_aside(#[case] width: usize, #[case] bright: f64) {
        let images = with_middle(width, &[(beside(MIDDLES[1], 14.0), bright)]);

        let analysis = measure(&images, &boxes());

        assert_eq!(analysis.images[1].streak, None, "{analysis:?}");
    }

    #[test]
    fn a_box_with_no_line_in_it_stays_a_box() {
        let mut images = images();
        images[1].1 = image(20, &[], 0.0);

        let analysis = measure(&images, &boxes());

        assert_eq!(analysis.images[1].detection, Some(found(MIDDLES[1])));
        assert_eq!(analysis.images[1].streak, None);
        assert_eq!(analysis.streaks(), 2);
    }

    #[test]
    fn follows_the_object_on_the_sky_when_the_telescope_moves() {
        // The middle image is taken 150 columns further on, so the line is that much back.
        let mut images = images();
        images[1].1 = image(20, &[MIDDLES[1]], 150.0);
        let moved = [MIDDLES[1][0] - 150.0, MIDDLES[1][1]];
        let mut boxes = boxes();
        boxes[1] = vec![found(moved)];

        let analysis = measure(&images, &boxes);

        assert_eq!(analysis.images[1].detection, Some(found(moved)));
        assert!(is_line(analysis.images[1].streak, moved), "{analysis:?}");
    }

    #[test]
    fn finds_the_start_of_a_line_that_runs_off_the_image() {
        // A line of 200 pixels. The telescope moves with the object, so that it is at (200,
        // 200) in two images. In the last one only its first 31 pixels are on the image.
        let line = [160.0, 120.0];
        let images = vec![
            (0, drawn(0, &[[200.0, 200.0]], [0.0, 0.0], line)),
            (1, drawn(20, &[[520.0, 440.0]], [320.0, 240.0], line)),
            (2, drawn(40, &[[840.0, 680.0]], [146.0, 480.0], line)),
        ];
        let whole = Detection {
            left: 117.0,
            top: 137.0,
            right: 283.0,
            bottom: 263.0,
            confidence: 0.8,
        };
        let part = Detection {
            left: 611.0,
            top: 137.0,
            right: 639.0,
            bottom: 162.0,
            confidence: 0.8,
        };

        let analysis = measure(&images, &[vec![whole], vec![whole], vec![part]]);

        let last = &analysis.images[2];
        assert_eq!(last.detection, Some(part));
        let streak = last.streak.unwrap();
        let [start, end] = streak.ends(last.width, last.height);
        let start = start.unwrap();
        assert!(
            (start[0] - 614.0).hypot(start[1] - 140.0) < 1.5,
            "{streak:?}"
        );
        assert_eq!(end, None, "{streak:?}");
    }

    #[rstest]
    #[case::no_box_at_all(0)]
    #[case::one_box(1)]
    fn one_box_or_none_gives_no_streak(#[case] count: usize) {
        let mut boxes = boxes();
        for boxes in boxes.iter_mut().skip(count) {
            boxes.clear();
        }

        let analysis = measure(&images(), &boxes);

        assert_eq!(analysis.streaks(), 0);
        assert!(
            analysis
                .images
                .iter()
                .all(|image| image.detection.is_none())
        );
        assert_eq!(analysis.images.len(), 3);
    }

    #[test]
    fn two_boxes_with_no_line_in_either_give_no_streak() {
        let images: Vec<_> = [(0, 0), (1, 20), (2, 40)]
            .map(|(index, second)| (index, image(second, &[], 0.0)))
            .into();

        let analysis = measure(&images, &boxes());

        assert_eq!(analysis.streaks(), 0);
        assert!(
            analysis
                .images
                .iter()
                .all(|image| image.detection.is_none())
        );
    }

    #[rstest]
    #[case::none(0, None)]
    #[case::too_few(2, None)]
    #[case::three(3, Some([0, 1, 2]))]
    #[case::four(4, Some([0, 2, 3]))]
    #[case::many(9, Some([0, 4, 8]))]
    fn uses_the_first_the_middle_and_the_last_image(
        #[case] count: usize,
        #[case] places: Option<[usize; 3]>,
    ) {
        assert_eq!(images_used(count), places);
    }
}
