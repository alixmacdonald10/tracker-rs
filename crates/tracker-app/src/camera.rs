//! Where the globe is seen from, and where a point lands on the screen.
//!
//! GPUI draws flat shapes only, so the points are projected here. Lengths are in Earth radii.

/// Degrees of turn for each pixel that the pointer moves.
const DEGREES_PER_PX: f64 = 0.35;
/// The most zoom. At zoom 1 the whole drawing is in view.
const MOST_ZOOM: f64 = 8.0;
/// The space around the drawing at zoom 1, as a factor of its radius.
const MARGIN: f64 = 1.1;

#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// The right ascension that the viewer looks from.
    turn_deg: f64,
    /// The declination that the viewer looks from.
    tilt_deg: f64,
    zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            turn_deg: 10.0,
            tilt_deg: 20.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    /// Turns the view as a drag of the pointer does: the near side follows the pointer.
    pub fn drag(&mut self, right_px: f64, down_px: f64) {
        self.turn_deg -= right_px * DEGREES_PER_PX;
        self.tilt_deg = (self.tilt_deg + down_px * DEGREES_PER_PX).clamp(-90.0, 90.0);
    }

    /// Makes everything `factor` times as large, within the limits.
    pub fn zoom_by(&mut self, factor: f64) {
        self.zoom = (self.zoom * factor).clamp(1.0, MOST_ZOOM);
    }

    /// The pixels for one Earth radius, where a drawing of radius `extent` has
    /// `half_side_px` pixels from its centre to the nearest edge.
    #[must_use]
    pub fn pixels_per_radius(&self, half_side_px: f64, extent: f64) -> f64 {
        half_side_px / (extent * MARGIN) * self.zoom
    }

    /// Where the viewer sees `point`.
    #[must_use]
    pub fn see(&self, [x, y, z]: [f64; 3]) -> Seen {
        let (sin_turn, cos_turn) = self.turn_deg.to_radians().sin_cos();
        let (sin_tilt, cos_tilt) = self.tilt_deg.to_radians().sin_cos();
        let right = y * cos_turn - x * sin_turn;
        let up = z * cos_tilt - (x * cos_turn + y * sin_turn) * sin_tilt;
        let towards_viewer = (x * cos_turn + y * sin_turn) * cos_tilt + z * sin_tilt;
        Seen {
            right,
            up,
            behind: towards_viewer < 0.0 && right.hypot(up) < 1.0,
        }
    }
}

/// A point as the viewer sees it, from the centre of the Earth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seen {
    pub right: f64,
    pub up: f64,
    /// The Earth hides the point.
    pub behind: bool,
}

/// The parts of a line that the Earth hides, or with `behind` false the parts that are in view.
/// A step with one hidden end counts as hidden.
#[must_use]
pub fn pieces(line: &[Seen], behind: bool) -> Vec<Vec<Seen>> {
    let mut pieces: Vec<Vec<Seen>> = Vec::new();
    let mut joined = false;
    for step in line.windows(2) {
        if (step[0].behind || step[1].behind) != behind {
            joined = false;
            continue;
        }
        match pieces.last_mut() {
            Some(piece) if joined => piece.push(step[1]),
            _ => pieces.push(step.to_vec()),
        }
        joined = true;
    }
    pieces
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// A viewer on the equator above right ascension 0.
    fn from_the_front() -> Camera {
        Camera {
            turn_deg: 0.0,
            tilt_deg: 0.0,
            zoom: 1.0,
        }
    }

    fn assert_seen(seen: Seen, right: f64, up: f64, behind: bool) {
        assert!(
            (seen.right - right).abs() < 1e-9
                && (seen.up - up).abs() < 1e-9
                && seen.behind == behind,
            "{seen:?} is not right {right}, up {up}, behind {behind}"
        );
    }

    #[rstest]
    #[case::nearest_point([1.0, 0.0, 0.0], 0.0, 0.0, false)]
    #[case::east_is_right([0.0, 1.0, 0.0], 1.0, 0.0, false)]
    #[case::north_is_up([0.0, 0.0, 1.0], 0.0, 1.0, false)]
    #[case::farthest_point([-1.0, 0.0, 0.0], 0.0, 0.0, true)]
    #[case::hidden_just_inside_the_edge([-3.0, 0.999, 0.0], 0.999, 0.0, true)]
    #[case::seen_just_past_the_edge([-3.0, 1.001, 0.0], 1.001, 0.0, false)]
    #[case::hidden_near_the_edge_on_a_diagonal([-3.0, 0.7, 0.7], 0.7, 0.7, true)]
    #[case::seen_past_the_edge_on_a_diagonal([-3.0, 0.72, 0.72], 0.72, 0.72, false)]
    #[case::in_front_of_the_earth([3.0, 0.0, 0.0], 0.0, 0.0, false)]
    fn sees_a_point(
        #[case] point: [f64; 3],
        #[case] right: f64,
        #[case] up: f64,
        #[case] behind: bool,
    ) {
        assert_seen(from_the_front().see(point), right, up, behind);
    }

    const SIN_60: f64 = 0.866_025_403_784_438_6;

    #[rstest]
    #[case::from_the_side(90.0, 0.0, [1.0, 0.0, 0.0], -1.0, 0.0, false)]
    #[case::from_above_the_pole(0.0, 90.0, [1.0, 0.0, 0.0], 0.0, -1.0, false)]
    #[case::from_the_side_and_above(90.0, 90.0, [0.0, 1.0, 0.0], 0.0, -1.0, false)]
    #[case::hidden_from_the_side(90.0, 0.0, [0.0, -3.0, 0.5], 0.0, 0.5, true)]
    // 0.1 behind the centre and 0.9 below it, as a viewer 60 degrees up sees it.
    #[case::hidden_from_high_up(
        0.0, 60.0, [0.9 * SIN_60 - 0.05, 0.0, -0.1 * SIN_60 - 0.45], 0.0, -0.9, true
    )]
    fn sees_from_where_the_viewer_is(
        #[case] turn_deg: f64,
        #[case] tilt_deg: f64,
        #[case] point: [f64; 3],
        #[case] right: f64,
        #[case] up: f64,
        #[case] behind: bool,
    ) {
        let camera = Camera {
            turn_deg,
            tilt_deg,
            zoom: 1.0,
        };

        assert_seen(camera.see(point), right, up, behind);
    }

    #[test]
    fn the_near_side_follows_a_drag() {
        let mut camera = from_the_front();

        // 100 pixels turn the view by 35 degrees.
        camera.drag(100.0, 0.0);
        assert_seen(
            camera.see([1.0, 0.0, 0.0]),
            35_f64.to_radians().sin(),
            0.0,
            false,
        );

        let mut camera = from_the_front();
        camera.drag(0.0, 100.0);
        assert_seen(
            camera.see([1.0, 0.0, 0.0]),
            0.0,
            -35_f64.to_radians().sin(),
            false,
        );
    }

    #[test]
    fn starts_a_little_above_the_equator_with_all_in_view() {
        let camera = Camera::default();
        let pole = camera.see([0.0, 0.0, 1.0]);

        assert!(pole.up > 0.9 && pole.up < 1.0 && !pole.behind, "{pole:?}");
        assert!((camera.pixels_per_radius(220.0, 2.0) - 100.0).abs() < 1e-9);
    }

    #[rstest]
    #[case::north(10_000.0, [0.0, 0.0, 1.0])]
    #[case::south(-10_000.0, [0.0, 0.0, -1.0])]
    fn a_long_drag_stops_above_the_pole(#[case] down_px: f64, #[case] pole: [f64; 3]) {
        let mut camera = from_the_front();

        camera.drag(0.0, down_px);

        assert_seen(camera.see(pole), 0.0, 0.0, false);
    }

    #[rstest]
    #[case::whole_drawing(&[], 100.0)]
    #[case::closer(&[2.0], 200.0)]
    #[case::stops_close(&[1_000.0], 800.0)]
    #[case::stops_far(&[0.001], 100.0)]
    #[case::comes_back_from_the_stop(&[1_000.0, 0.5], 400.0)]
    fn zooms_within_limits(#[case] factors: &[f64], #[case] pixels: f64) {
        let mut camera = from_the_front();
        for factor in factors {
            camera.zoom_by(*factor);
        }

        // A drawing of radius 2 in a space of 220 pixels from the centre to the edge.
        assert!((camera.pixels_per_radius(220.0, 2.0) - pixels).abs() < 1e-9);
    }

    fn line(behind: &[bool]) -> Vec<Seen> {
        behind
            .iter()
            .zip(0..)
            .map(|(behind, at)| Seen {
                right: f64::from(at),
                up: 0.0,
                behind: *behind,
            })
            .collect()
    }

    fn places(pieces: &[Vec<Seen>]) -> Vec<Vec<f64>> {
        pieces
            .iter()
            .map(|piece| piece.iter().map(|seen| seen.right).collect())
            .collect()
    }

    #[rstest]
    #[case::nothing(&[], vec![], vec![])]
    #[case::one_point(&[false], vec![], vec![])]
    #[case::all_in_front(&[false, false, false], vec![vec![0.0, 1.0, 2.0]], vec![])]
    #[case::all_behind(&[true, true], vec![], vec![vec![0.0, 1.0]])]
    // A step with one hidden end counts as hidden, so the two sides cover the whole line.
    #[case::goes_behind_and_comes_back(
        &[false, false, true, false, false],
        vec![vec![0.0, 1.0], vec![3.0, 4.0]],
        vec![vec![1.0, 2.0, 3.0]],
    )]
    fn cuts_a_line_where_the_earth_hides_it(
        #[case] behind: &[bool],
        #[case] in_front: Vec<Vec<f64>>,
        #[case] hidden: Vec<Vec<f64>>,
    ) {
        let line = line(behind);

        assert_eq!(places(&pieces(&line, false)), in_front);
        assert_eq!(places(&pieces(&line, true)), hidden);
    }
}
