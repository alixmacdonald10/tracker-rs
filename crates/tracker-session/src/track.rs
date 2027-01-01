//! Picks the boxes of one object: one box in each image, moving steadily, and shaped like the
//! line that such a motion draws. It works on numbers only, with no pixels.

/// How far a box can be from the steady motion, in pixels of the picture that the model reads.
pub(crate) const SLACK: f64 = 5.0;
/// A box can be this much wider or taller than the line, in the same pixels.
const PADDING: f64 = 12.0;
/// A box that is all on the image can be this much narrower or lower than the line.
const SHORTFALL: f64 = 8.0;
/// A shorter line is not a moving object: a star or a fault stays in its place.
const SHORTEST: f64 = 4.0;
/// The times that the motion is fitted again for a box that is cut by the edge. Each time
/// halves the error at least.
const CUT_ROUNDS: usize = 4;
// shortcut: only the first boxes of each image are tried, which the model gives best first.
// Search in a smarter way if a real image ever has more.
const BOXES_TRIED: usize = 20;

/// One box, on the plane that touches the sky at one point of the group.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Candidate {
    /// The middle, in degrees east and north.
    pub at: [f64; 2],
    /// The width and height in image pixels.
    pub size_px: [f64; 2],
    /// For columns and for rows: whether the box touches the first and the last edge. A box
    /// that does can show only a part of the line.
    pub touches: [[bool; 2]; 2],
}

impl Candidate {
    pub(crate) fn at_edge(&self) -> bool {
        self.touches.iter().flatten().any(|&touches| touches)
    }
}

/// What one image says about where a moving object can be.
#[derive(Debug, Clone)]
pub(crate) struct View {
    /// The middle of the exposure, in seconds from one time of the group.
    pub time_s: f64,
    pub exposure_s: f64,
    /// Degrees on the plane for one pixel: the rows are east and north, the columns are one
    /// pixel to the right and one row on.
    pub scale: [[f64; 2]; 2],
    /// Image pixels for each pixel of the picture that the model reads.
    pub model_px: f64,
    pub boxes: Vec<Candidate>,
}

impl View {
    /// The pixels that cover `offset` degrees on the plane, as columns and rows.
    pub(crate) fn pixels(&self, offset: [f64; 2]) -> [f64; 2] {
        let [[a, b], [c, d]] = self.scale;
        let determinant = a * d - b * c;
        [
            (d * offset[0] - b * offset[1]) / determinant,
            (a * offset[1] - c * offset[0]) / determinant,
        ]
    }

    /// The middle of the whole line, on the plane, when `found` shows only a part of `line`.
    /// It is the middle of the box when the box is not cut.
    fn middle_of_line(&self, found: &Candidate, line: [f64; 2]) -> [f64; 2] {
        // The part of the line that is missing, by the cut side that says the most. Its sign
        // is the way along the line that leads off the image there.
        let missing = (0..2)
            .filter_map(|axis| {
                let side = match found.touches[axis] {
                    [true, false] => -1.0,
                    [false, true] => 1.0,
                    _ => return None,
                };
                let part = 1.0 - found.size_px[axis] / line[axis].abs();
                (part > 0.0).then(|| part.copysign(side * line[axis]))
            })
            .max_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0);
        let [column, row] = line.map(|length| length * missing / 2.0);
        let [[a, b], [c, d]] = self.scale;
        [
            found.at[0] + a * column + b * row,
            found.at[1] + c * column + d * row,
        ]
    }
}

/// The motion of one object through the images.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Track {
    /// For each image, the box that shows the object, if the model found one.
    pub picks: Vec<Option<usize>>,
    /// Degrees east and north in each second.
    pub velocity: [f64; 2],
    /// Where the object is at time 0.
    pub origin: [f64; 2],
}

impl Track {
    pub(crate) fn place(&self, time_s: f64) -> [f64; 2] {
        [0, 1].map(|axis| self.origin[axis] + self.velocity[axis] * time_s)
    }

    /// The line that the object draws in `view`, as columns and rows from start to end.
    pub(crate) fn line(&self, view: &View) -> [f64; 2] {
        view.pixels(self.velocity.map(|speed| speed * view.exposure_s))
    }
}

/// A motion, and what speaks for it.
struct Judged {
    track: Track,
    /// The number of boxes on it, and how many of them are not at the edge.
    boxes: usize,
    whole: usize,
    /// How far the boxes are from it, in pixels of the picture that the model reads.
    misfit: f64,
}

// TODO: find several objects in one image.
/// The steady motion that the most images show, and of those the one that fits the boxes best.
/// `None` when no two boxes can be one object.
pub(crate) fn find(views: &[View]) -> Option<Track> {
    // Every way to take one box, or none, from each image.
    let mut choices: Vec<Vec<Option<usize>>> = vec![Vec::new()];
    for view in views {
        let boxes = 0..view.boxes.len().min(BOXES_TRIED);
        choices = choices
            .into_iter()
            .flat_map(|picks| {
                std::iter::once(None)
                    .chain(boxes.clone().map(Some))
                    .map(move |next| [picks.as_slice(), &[next]].concat())
            })
            .collect();
    }
    choices
        .into_iter()
        .filter_map(|picks| judge(views, picks))
        .max_by(|a, b| {
            // A box at the edge tells less, so whole boxes count before the fit.
            a.boxes
                .cmp(&b.boxes)
                .then_with(|| a.whole.cmp(&b.whole))
                .then_with(|| b.misfit.total_cmp(&a.misfit))
        })
        .map(|judged| judged.track)
}

/// The motion through the picked boxes, and how badly they fit it. `None` when they cannot be
/// one object.
fn judge(views: &[View], picks: Vec<Option<usize>>) -> Option<Judged> {
    let chosen: Vec<(&View, Candidate)> = views
        .iter()
        .zip(&picks)
        .filter_map(|(view, pick)| pick.map(|index| (view, view.boxes[index])))
        .collect();
    // A box at the edge has its middle beside the middle of the line, so it does not set the
    // motion when two others can.
    let whole = chosen.iter().filter(|(_, found)| !found.at_edge()).count();
    let (velocity, origin) = steady_motion(
        chosen
            .iter()
            .filter(|(_, found)| whole < 2 || !found.at_edge())
            .map(|(view, found)| (view.time_s, found.at)),
    )?;
    let mut track = Track {
        picks,
        velocity,
        origin,
    };
    if whole < 2 {
        // It must set the motion, so move its middle out to that of the line, and fit again.
        for _ in 0..CUT_ROUNDS {
            (track.velocity, track.origin) = steady_motion(chosen.iter().map(|(view, found)| {
                let line = track.line(view);
                (view.time_s, view.middle_of_line(found, line))
            }))?;
        }
    }

    let mut misfit = 0.0;
    for (view, found) in &chosen {
        let line = track.line(view);
        let length = line[0].hypot(line[1]);
        if length.is_nan() || length < SHORTEST * view.model_px {
            return None;
        }
        let place = track.place(view.time_s);
        let miss = view.pixels([found.at[0] - place[0], found.at[1] - place[1]]);
        let along = (miss[0] * line[0] + miss[1] * line[1]) / length;
        let across = (miss[1] * line[0] - miss[0] * line[1]) / length;
        let slack = SLACK * view.model_px;
        let part = if found.at_edge() { length / 2.0 } else { 0.0 };
        if across.abs() > slack || along.abs() > slack + part {
            return None;
        }
        let mut wrong_size = 0.0;
        for axis in 0..2 {
            let more = found.size_px[axis] - line[axis].abs();
            let too_small = !found.at_edge() && more < -SHORTFALL * view.model_px;
            if more > PADDING * view.model_px || too_small {
                return None;
            }
            wrong_size += if found.at_edge() {
                more.max(0.0)
            } else {
                more.abs()
            };
        }
        misfit += (miss[0].hypot(miss[1]) + wrong_size) / view.model_px;
    }
    #[allow(clippy::cast_precision_loss)] // A group has few images.
    let mean = misfit / chosen.len() as f64;
    Some(Judged {
        track,
        boxes: chosen.len(),
        whole,
        misfit: mean,
    })
}

/// The velocity and the place at time 0 of the straight motion nearest to the places. `None`
/// when they are all at one time.
fn steady_motion(places: impl Iterator<Item = (f64, [f64; 2])>) -> Option<([f64; 2], [f64; 2])> {
    let places: Vec<_> = places.collect();
    #[allow(clippy::cast_precision_loss)] // A group has few images.
    let count = places.len() as f64;
    let time = places.iter().map(|(time, _)| time).sum::<f64>() / count;
    let middle = [0, 1].map(|axis| places.iter().map(|(_, at)| at[axis]).sum::<f64>() / count);
    let spread: f64 = places.iter().map(|(t, _)| (t - time).powi(2)).sum();
    if spread <= 0.0 {
        return None;
    }
    let velocity = [0, 1].map(|axis| {
        places
            .iter()
            .map(|(t, at)| (t - time) * (at[axis] - middle[axis]))
            .sum::<f64>()
            / spread
    });
    let origin = [0, 1].map(|axis| middle[axis] - velocity[axis] * time);
    Some((velocity, origin))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// One pixel is a thousandth of a degree, east is to the left and north is up.
    const SCALE: [[f64; 2]; 2] = [[-0.001, 0.0], [0.0, -0.001]];
    /// The object moves 4 pixels right and 3 down in each second, so a line of 10 s is 40 by 30.
    const SPEED: [f64; 2] = [-0.004, -0.003];

    /// A box that touches no edge, and one that touches each.
    const NONE: [[bool; 2]; 2] = [[false, false], [false, false]];
    const LEFT: [[bool; 2]; 2] = [[true, false], [false, false]];
    const RIGHT: [[bool; 2]; 2] = [[false, true], [false, false]];
    const TOP: [[bool; 2]; 2] = [[false, false], [true, false]];
    const BOTTOM: [[bool; 2]; 2] = [[false, false], [false, true]];

    /// The box of the line that the object draws in the image at `time_s`.
    fn true_box(time_s: f64) -> Candidate {
        Candidate {
            at: [SPEED[0] * time_s, SPEED[1] * time_s],
            size_px: [46.0, 36.0],
            touches: NONE,
        }
    }

    fn view(time_s: f64, boxes: Vec<Candidate>) -> View {
        View {
            time_s,
            exposure_s: 10.0,
            scale: SCALE,
            model_px: 2.0,
            boxes,
        }
    }

    /// Three images, 20 s apart, each with the one right box.
    fn steady() -> Vec<View> {
        [0.0, 20.0, 40.0]
            .map(|time| view(time, vec![true_box(time)]))
            .to_vec()
    }

    /// `at` moved by `columns` and `rows` pixels.
    fn shifted(at: [f64; 2], columns: f64, rows: f64) -> [f64; 2] {
        [at[0] - columns * 0.001, at[1] - rows * 0.001]
    }

    fn close(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9
    }

    fn picks(views: &[View]) -> Option<Vec<Option<usize>>> {
        find(views).map(|track| track.picks)
    }

    #[test]
    fn follows_a_steady_object() {
        let track = find(&steady()).unwrap();

        assert_eq!(track.picks, [Some(0), Some(0), Some(0)]);
        for axis in 0..2 {
            assert!(
                (track.velocity[axis] - SPEED[axis]).abs() < 1e-9,
                "{track:?}"
            );
            assert!((track.place(10.0)[axis] - SPEED[axis] * 10.0).abs() < 1e-9);
        }
        let line = track.line(&steady()[0]);
        assert!(
            (line[0] - 40.0).abs() < 1e-9 && (line[1] - 30.0).abs() < 1e-9,
            "{line:?}"
        );
    }

    #[test]
    fn leaves_out_a_false_box() {
        let mut views = steady();
        let mut false_box = true_box(20.0);
        false_box.at = shifted(false_box.at, 200.0, -150.0);
        views[1].boxes.insert(0, false_box);

        assert_eq!(picks(&views), Some(vec![Some(0), Some(1), Some(0)]));
    }

    #[test]
    fn takes_the_box_nearest_to_the_motion() {
        let mut views = steady();
        let mut near = true_box(20.0);
        near.at = shifted(near.at, 6.0, 6.0);
        views[1].boxes.insert(0, near);

        assert_eq!(picks(&views), Some(vec![Some(0), Some(1), Some(0)]));
    }

    #[test]
    fn takes_the_box_with_the_size_nearest_to_the_line() {
        let mut views = steady();
        views[2].boxes.clear();
        let mut wide = true_box(20.0);
        wide.size_px = [62.0, 36.0];
        views[1].boxes.insert(0, wide);

        assert_eq!(picks(&views), Some(vec![Some(0), Some(1), None]));
    }

    #[rstest]
    #[case::the_first(0, [None, Some(0), Some(0)])]
    #[case::the_middle(1, [Some(0), None, Some(0)])]
    #[case::the_last(2, [Some(0), Some(0), None])]
    fn two_boxes_are_enough(#[case] missed: usize, #[case] expected: [Option<usize>; 3]) {
        let mut views = steady();
        views[missed].boxes.clear();

        let track = find(&views).unwrap();

        assert_eq!(track.picks, expected);
        // The motion says where the object is in the image that missed it.
        let time = views[missed].time_s;
        assert!(close(track.place(time), SPEED.map(|speed| speed * time)));
    }

    #[rstest]
    #[case::no_box(0)]
    #[case::one_box(1)]
    fn one_box_is_not_a_motion(#[case] count: usize) {
        let mut views = steady();
        for view in views.iter_mut().skip(count) {
            view.boxes.clear();
        }

        assert_eq!(picks(&views), None);
    }

    #[rstest]
    // The pixels that the model reads are 2 image pixels, so the slack is 10 image pixels. A
    // box that is wrong by 3 times as much in the last image leaves the three.
    #[case::a_little_off(12.0, 3)]
    #[case::far_off(90.0, 2)]
    fn a_box_off_the_motion_does_not_belong(#[case] columns: f64, #[case] count: usize) {
        let mut views = steady();
        views[2].boxes[0].at = shifted(views[2].boxes[0].at, columns, 0.0);

        let found = picks(&views).unwrap();

        assert_eq!(found.iter().flatten().count(), count, "{found:?}");
    }

    #[rstest]
    // A line of 40 columns. A box can be 24 pixels wider and 16 narrower.
    #[case::wider(63.0, true)]
    #[case::too_wide(65.0, false)]
    #[case::narrower(25.0, true)]
    #[case::too_narrow(23.0, false)]
    fn a_box_must_have_the_width_of_the_line(#[case] width: f64, #[case] belongs: bool) {
        let mut views = steady();
        views[1].boxes[0].size_px[0] = width;

        assert_eq!(picks(&views).unwrap()[1].is_some(), belongs);
    }

    #[rstest]
    // A line of 30 rows.
    #[case::too_tall(55.0, false)]
    #[case::too_low(13.0, false)]
    fn a_box_must_have_the_height_of_the_line(#[case] height: f64, #[case] belongs: bool) {
        let mut views = steady();
        views[1].boxes[0].size_px[1] = height;

        assert_eq!(picks(&views).unwrap()[1].is_some(), belongs);
    }

    #[test]
    fn a_box_at_the_edge_can_show_a_part_of_the_line() {
        let mut views = steady();
        let last = &mut views[2].boxes[0];
        // Half of the line is off the image, and the middle of the box moves back with it.
        last.touches = RIGHT;
        last.size_px = [16.0, 12.0];
        last.at = shifted(last.at, -20.0, -15.0);

        let track = find(&views).unwrap();

        assert_eq!(track.picks, [Some(0), Some(0), Some(0)]);
        // The part does not pull the motion.
        for axis in 0..2 {
            assert!(
                (track.velocity[axis] - SPEED[axis]).abs() < 1e-9,
                "{track:?}"
            );
        }
    }

    #[test]
    fn a_box_at_the_edge_must_still_be_beside_the_line() {
        let mut views = steady();
        let last = &mut views[2].boxes[0];
        last.touches = RIGHT;
        last.at = shifted(last.at, -15.0, 20.0);

        assert_eq!(picks(&views).unwrap()[2], None);
    }

    #[test]
    fn two_boxes_at_the_edge_still_give_a_motion() {
        let mut views = steady();
        views[0].boxes[0].touches = LEFT;
        views[1].boxes[0].touches = BOTTOM;
        views[2].boxes.clear();

        assert_eq!(picks(&views), Some(vec![Some(0), Some(0), None]));
    }

    // The object moves right and down, or with `way` at -1 left and up. The box shows 16 by 12
    // pixels of the line of 40 by 30, and its middle is the middle of that part: 12 by 9 pixels
    // in from the middle of the line.
    #[rstest]
    #[case::leaves_at_the_right(1.0, 2, RIGHT, -1.0)]
    #[case::leaves_at_the_bottom(1.0, 2, BOTTOM, -1.0)]
    #[case::comes_in_at_the_left(1.0, 0, LEFT, 1.0)]
    #[case::comes_in_at_the_top(1.0, 0, TOP, 1.0)]
    #[case::leaves_at_the_left(-1.0, 2, LEFT, 1.0)]
    #[case::leaves_at_the_top(-1.0, 2, TOP, 1.0)]
    #[case::comes_in_at_the_right(-1.0, 0, RIGHT, -1.0)]
    #[case::comes_in_at_the_bottom(-1.0, 0, BOTTOM, -1.0)]
    // Both sides are cut: the columns lose more than the rows, so they say how much is missing.
    #[case::at_a_corner(1.0, 2, [[false, true], [false, true]], -1.0)]
    fn a_cut_box_does_not_pull_the_motion_when_an_image_has_no_box(
        #[case] way: f64,
        #[case] cut: usize,
        #[case] touches: [[bool; 2]; 2],
        #[case] inward: f64,
    ) {
        let mut views = steady();
        for view in &mut views {
            view.boxes[0].at = view.boxes[0].at.map(|at| way * at);
        }
        views[1].boxes.clear();
        let found = &mut views[cut].boxes[0];
        found.touches = touches;
        // At a corner, the rows lose little: a box is a bit larger than its line.
        let corner = touches[0] != [false; 2] && touches[1] != [false; 2];
        found.size_px = if corner { [16.0, 24.0] } else { [16.0, 12.0] };
        found.at = shifted(found.at, 12.0 * inward, 9.0 * inward);

        let track = find(&views).unwrap();

        assert_eq!(track.picks.iter().flatten().count(), 2);
        // Each round of the fit halves the error at least.
        let (got, time) = (track.place(20.0), 20.0);
        let want = SPEED.map(|speed| way * speed * time);
        assert!(
            (got[0] - want[0]).hypot(got[1] - want[1]) < 0.001,
            "{track:?}"
        );
    }

    // A box of the full size at the edge is not cut, whatever its place.
    #[test]
    fn a_whole_box_at_the_edge_stays_where_it_is() {
        let mut views = steady();
        views[0].boxes[0].touches = LEFT;
        views[1].boxes.clear();
        views[2].boxes[0].touches = RIGHT;

        let track = find(&views).unwrap();

        assert!(close(track.velocity, SPEED), "{track:?}");
    }

    #[test]
    fn a_thing_that_does_not_move_is_no_object() {
        let still = Candidate {
            at: [0.0, 0.0],
            size_px: [20.0, 20.0],
            touches: NONE,
        };
        let views = [0.0, 20.0, 40.0].map(|time| view(time, vec![still]));

        assert_eq!(picks(&views), None);
    }

    #[test]
    fn tries_only_the_first_twenty_boxes_of_an_image() {
        let junk = |number: u32| {
            let mut found = true_box(20.0);
            found.at = shifted(found.at, 100.0 * f64::from(number), 300.0);
            found
        };
        let mut views = steady();
        views[1].boxes = (1..=19).map(junk).chain([true_box(20.0)]).collect();
        assert_eq!(picks(&views).unwrap()[1], Some(19));

        views[1].boxes.insert(0, junk(20));

        assert_eq!(picks(&views).unwrap()[1], None);
    }

    #[test]
    fn an_image_with_no_scale_gives_no_motion() {
        let mut views = steady();
        for view in &mut views {
            view.scale = [[0.0; 2]; 2];
        }

        assert_eq!(picks(&views), None);
    }

    #[test]
    fn does_not_mix_the_boxes_of_two_objects() {
        // A second object, slower, the other way and with a shorter line, well away.
        let other = |time_s: f64| Candidate {
            at: shifted([0.002 * time_s, 0.0], 0.0, 300.0),
            size_px: [26.0, 6.0],
            touches: NONE,
        };
        // The boxes of the two are listed in another order in the middle image.
        let views = [
            view(0.0, vec![other(0.0), true_box(0.0)]),
            view(20.0, vec![true_box(20.0), other(20.0)]),
            view(40.0, vec![other(40.0), true_box(40.0)]),
        ];

        let found = picks(&views).unwrap();

        let one = [Some(1), Some(0), Some(1)];
        let two = [Some(0), Some(1), Some(0)];
        assert!(found == one || found == two, "{found:?}");
    }

    #[test]
    fn follows_an_object_in_a_turned_image() {
        // The last image is turned half way round, as after a flip of the telescope.
        let mut views = steady();
        views[2].scale = [[0.001, 0.0], [0.0, 0.001]];

        assert_eq!(picks(&views), Some(vec![Some(0), Some(0), Some(0)]));
        let line = find(&views).unwrap().line(&views[2]);
        assert!(
            (line[0] + 40.0).abs() < 1e-9 && (line[1] + 30.0).abs() < 1e-9,
            "{line:?}"
        );
    }
}
