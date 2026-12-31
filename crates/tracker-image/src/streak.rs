//! Measures a streak: fits a blurred line to the pixels near where one is expected.

use nalgebra::{SMatrix, SVector};

/// Pixels farther than this from the expected line are not fitted.
const HALF_BAND_PX: f64 = 10.0;
/// The room around the expected line that the sky level and noise come from.
const MARGIN_PX: f64 = 25.0;
/// How far the fit can move the middle, in each of columns and rows.
const MOVE_PX: f64 = 25.0;
/// How far the fit can turn the line.
const TURN_RAD: f64 = 0.15;
/// The shortest and longest line, as parts of the expected length.
const LENGTH_PARTS: [f64; 2] = [0.6, 1.4];
/// The narrowest and widest blur across the line, as a standard deviation in pixels.
const BLUR_PX: [f64; 2] = [0.6, 6.0];
/// The highest or lowest sky level near the line, in units of the noise.
const SKY_NOISES: f64 = 5.0;
/// A pixel that misses the line by more than this many noises counts less, as a star does.
const OUTLIER_NOISES: f64 = 2.0;
/// Where the fit can start, as pixels to the side of the expected line.
const START_SHIFTS_PX: [f64; 5] = [0.0, -3.0, 3.0, -6.0, 6.0];
/// The most steps of the fit. It stops much sooner on a clear streak.
const STEPS: usize = 100;
/// An end nearer than this to the edge is off the detector, because the fit invents it.
const EDGE_PX: f64 = 6.0;
const PARAMETERS: usize = 7;
/// The equal parts of a line that must each stand above the sky.
const PARTS: u8 = 4;

/// The middle (column and row), angle, length, blur, brightness and sky level of a line.
type Line = [f64; PARAMETERS];

/// Where to look for a streak. The angle points the way the object moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Seed {
    /// Column and row, counted from 0.
    pub middle: [f64; 2],
    /// From the columns toward the rows.
    pub angle_rad: f64,
    pub length: f64,
}

/// The line that the fit finds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Streak {
    /// Column and row at the start of the exposure.
    pub start: [f64; 2],
    /// Column and row at the end of the exposure.
    pub end: [f64; 2],
    /// How far the faintest quarter of the line stands above the sky near it, in units of the
    /// noise. It is the median of the pixels at the middle of the line there.
    pub strength: f64,
}

impl Streak {
    /// Fits a line near `seed` to an image of `width` columns, given row by row. `None` when
    /// the image holds too few pixels there, or the line goes so far to the side of the
    /// expected one, on the image, that the fit did not read the pixels there.
    #[must_use]
    pub fn fit(pixels: &[u16], width: usize, seed: Seed) -> Option<Self> {
        let window = Window::around(pixels, width, seed)?;
        let core = |line: &Line, half_band: f64, half_length: f64| {
            median(window.pixels.iter().filter_map(|&([column, row], value)| {
                let [along, across] = from_middle(line, column, row);
                (along.abs() < half_length && across.abs() < half_band).then_some(value)
            }))
        };

        let [column, row] = seed.middle;
        let (sin, cos) = seed.angle_rad.sin_cos();
        // A thin line does not pull the fit from a few pixels away, so first try places
        // beside the expected one.
        let start = START_SHIFTS_PX
            .iter()
            .map(|shift| {
                let [column, row] = [column - sin * shift, row + cos * shift];
                let mut line = [column, row, seed.angle_rad, seed.length, 2.0, 0.0, 0.0];
                let brightness = core(&line, 2.0, seed.length / 2.0);
                line[5] = brightness.map_or(window.noise, |value| value.max(window.noise));
                (window.cost(&line), line)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        let line = window.fit(start, bounds(seed, window.noise));

        let [column, row, angle, length, _, _, sky] = line;
        let (sin, cos) = angle.sin_cos();
        let half = [cos * length / 2.0, sin * length / 2.0];
        // The fit can turn and move the line out of the pixels that it read. It then saw only a
        // part of what is there, such as the edge of a line or of a star.
        let height = pixels.len() / width;
        let visible = on_image([column, row], half, [width, height]);
        if !visible.into_iter().all(|[x, y]| window.holds(x, y)) {
            return None;
        }
        // The weakest part, so that a star or two on the way do not make a line. A part that
        // is off the image has no pixels and does not count.
        let part_length = length / f64::from(PARTS);
        let strength = (0..PARTS)
            .filter_map(|part| {
                let from = -length / 2.0 + f64::from(part) * part_length;
                let part = from..from + part_length;
                median(window.pixels.iter().filter_map(|&([column, row], value)| {
                    let [along, across] = from_middle(&line, column, row);
                    (across.abs() < 1.5 && part.contains(&along)).then_some(value)
                }))
            })
            .map(|value| (value - sky) / window.noise)
            .min_by(f64::total_cmp)
            .unwrap_or(0.0);
        Some(Self {
            start: [column - half[0], row - half[1]],
            end: [column + half[0], row + half[1]],
            strength,
        })
    }

    /// The start and the end, each `None` when it is off an image of `width` by `height`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)] // An image side is small.
    pub fn ends(&self, width: usize, height: usize) -> [Option<[f64; 2]>; 2] {
        let inside =
            |value: f64, side: usize| value > EDGE_PX && value < side as f64 - 1.0 - EDGE_PX;
        [self.start, self.end]
            .map(|end| (inside(end[0], width) && inside(end[1], height)).then_some(end))
    }
}

/// The pixels that a fit looks at, with the sky level near them taken away.
struct Window {
    /// Column and row, and the value. Only the pixels near the expected line.
    pixels: Vec<([f64; 2], f64)>,
    /// The standard deviation of the sky noise.
    noise: f64,
    /// The expected line. Only its middle and angle are used.
    expected: Line,
}

impl Window {
    #[allow(
        clippy::cast_possible_truncation, // The places are limited to the image.
        clippy::cast_sign_loss,
        clippy::cast_precision_loss // An image side is small.
    )]
    fn around(pixels: &[u16], width: usize, seed: Seed) -> Option<Self> {
        let Seed {
            middle: [column, row],
            angle_rad,
            length,
        } = seed;
        let numbers = [column, row, angle_rad, length];
        if width == 0 || length <= 0.0 || !numbers.iter().all(|number| number.is_finite()) {
            return None;
        }
        let height = pixels.len() / width;
        let (sin, cos) = angle_rad.sin_cos();
        let range = |middle: f64, part: f64, side: usize| {
            let half = part.abs() * length / 2.0 + MARGIN_PX;
            let first = (middle - half).max(0.0) as usize;
            let last = (middle + half + 1.0).clamp(0.0, side as f64) as usize;
            first.min(last)..last
        };
        let columns = range(column, cos, width);
        let near: Vec<([f64; 2], f64)> = range(row, sin, height)
            .flat_map(|y| columns.clone().map(move |x| (x, y)))
            .map(|(x, y)| ([x as f64, y as f64], f64::from(pixels[y * width + x])))
            .collect();

        let sky = median(near.iter().map(|&(_, value)| value))?;
        let spread = median(near.iter().map(|&(_, value)| (value - sky).abs()))?;
        // The median distance from the median, as a standard deviation.
        let noise = (1.4826 * spread).max(1.0);
        let mut window = Self {
            pixels: Vec::new(),
            noise,
            expected: [column, row, angle_rad, length, 0.0, 0.0, 0.0],
        };
        window.pixels = near
            .into_iter()
            .filter(|&([x, y], _)| window.holds(x, y))
            .map(|(at, value)| (at, value - sky))
            .collect();
        (window.pixels.len() > PARAMETERS).then_some(window)
    }

    /// Whether the place `x`, `y` is near enough to the expected line for the fit to read it.
    fn holds(&self, x: f64, y: f64) -> bool {
        from_middle(&self.expected, x, y)[1].abs() < HALF_BAND_PX
    }

    /// The line within `bounds` that is nearest to the pixels. It uses Levenberg-Marquardt
    /// steps, and weights that make a large miss count as its size, not as its square.
    fn fit(&self, start: Line, bounds: [[f64; 2]; PARAMETERS]) -> Line {
        let within = |mut line: Line| {
            for (value, [low, high]) in line.iter_mut().zip(bounds) {
                *value = value.clamp(low, high);
            }
            line
        };
        let mut line = within(start);
        let mut cost = self.cost(&line);
        let mut damping = 1e-3;
        for _ in 0..STEPS {
            let (mut matrix, mut gradient) = self.normal_equations(&line);
            // A value at a bound that the pixels push against does not move.
            for (index, [low, high]) in bounds.into_iter().enumerate() {
                let held = (line[index] <= low && gradient[index] > 0.0)
                    || (line[index] >= high && gradient[index] < 0.0);
                if held {
                    matrix.row_mut(index).fill(0.0);
                    matrix.column_mut(index).fill(0.0);
                    matrix[(index, index)] = 1.0;
                    gradient[index] = 0.0;
                }
            }
            let better = loop {
                let mut damped = matrix;
                for index in 0..PARAMETERS {
                    damped[(index, index)] += damping * matrix[(index, index)].max(1e-9);
                }
                if let Some(solved) = damped.cholesky() {
                    let step = solved.solve(&gradient);
                    let trial = within(std::array::from_fn(|index| line[index] - step[index]));
                    let trial_cost = self.cost(&trial);
                    if trial_cost < cost {
                        break Some((trial, trial_cost));
                    }
                }
                damping *= 10.0;
                if damping > 1e8 {
                    break None;
                }
            };
            let Some((next, next_cost)) = better else {
                break;
            };
            let gain = cost - next_cost;
            (line, cost) = (next, next_cost);
            damping *= 0.3;
            if gain <= 1e-9 * cost {
                break;
            }
        }
        line
    }

    fn cost(&self, line: &Line) -> f64 {
        let model = Model::of(line);
        self.pixels
            .iter()
            .map(|&([x, y], value)| {
                let miss = (model.value(x, y) - value) / self.noise / OUTLIER_NOISES;
                (1.0 + miss * miss).sqrt() - 1.0
            })
            .sum::<f64>()
            * OUTLIER_NOISES
            * OUTLIER_NOISES
    }

    /// The matrix and the gradient of one step, with the slopes found by small changes.
    fn normal_equations(
        &self,
        line: &Line,
    ) -> (
        SMatrix<f64, PARAMETERS, PARAMETERS>,
        SVector<f64, PARAMETERS>,
    ) {
        let steps: Line = [
            1e-4,
            1e-4,
            1e-6,
            1e-4,
            1e-4,
            1e-4 * self.noise,
            1e-4 * self.noise,
        ];
        let model = Model::of(line);
        let changed: [Model; PARAMETERS] = std::array::from_fn(|index| {
            let mut line = *line;
            line[index] += steps[index];
            Model::of(&line)
        });
        let mut matrix = SMatrix::zeros();
        let mut gradient = SVector::zeros();
        for &([x, y], value) in &self.pixels {
            let here = model.value(x, y);
            let miss = (here - value) / self.noise;
            let weight = 1.0 / (1.0 + (miss / OUTLIER_NOISES).powi(2)).sqrt();
            let slopes = SVector::<f64, PARAMETERS>::from_fn(|index, _| {
                (changed[index].value(x, y) - here) / steps[index] / self.noise
            });
            matrix += weight * slopes * slopes.transpose();
            gradient += weight * miss * slopes;
        }
        (matrix, gradient)
    }
}

/// The brightness that a line gives to each pixel.
struct Model {
    line: Line,
    sin: f64,
    cos: f64,
}

impl Model {
    fn of(line: &Line) -> Self {
        let (sin, cos) = line[2].sin_cos();
        Self {
            line: *line,
            sin,
            cos,
        }
    }

    /// A line of even brightness, blurred by a round Gaussian, on a flat sky.
    fn value(&self, x: f64, y: f64) -> f64 {
        let [column, row, _, length, blur, brightness, sky] = self.line;
        let (right, down) = (x - column, y - row);
        let along = right * self.cos + down * self.sin;
        let across = down * self.cos - right * self.sin;
        let k = std::f64::consts::SQRT_2 * blur;
        let part =
            0.5 * (libm::erf((along + length / 2.0) / k) - libm::erf((along - length / 2.0) / k));
        sky + brightness * part * (-across * across / (2.0 * blur * blur)).exp()
    }
}

/// The two ends of the part that is on an image of `size`, for the line that goes `half` to
/// each side of `middle`.
#[allow(clippy::cast_precision_loss)] // An image side is small.
fn on_image(middle: [f64; 2], half: [f64; 2], size: [usize; 2]) -> [[f64; 2]; 2] {
    // The ends are at -1 and 1 times `half`. A side of the image can cut off some of that.
    let [mut first, mut last] = [-1.0_f64, 1.0];
    // A line along an axis is not cut by the sides that it runs beside.
    for axis in (0..2).filter(|&axis| half[axis] != 0.0) {
        let low = -middle[axis] / half[axis];
        let high = (size[axis] as f64 - 1.0 - middle[axis]) / half[axis];
        first = first.max(low.min(high));
        last = last.min(low.max(high));
    }
    [first, last].map(|part| [0, 1].map(|axis| middle[axis] + part * half[axis]))
}

/// How far the pixel at `x`, `y` is from the middle of `line`, along it and across it.
fn from_middle(line: &Line, x: f64, y: f64) -> [f64; 2] {
    let (sin, cos) = line[2].sin_cos();
    let (right, down) = (x - line[0], y - line[1]);
    [right * cos + down * sin, down * cos - right * sin]
}

/// The lowest and highest value of each part of the line.
fn bounds(seed: Seed, noise: f64) -> [[f64; 2]; PARAMETERS] {
    let around = |value: f64, by: f64| [value - by, value + by];
    [
        around(seed.middle[0], MOVE_PX),
        around(seed.middle[1], MOVE_PX),
        around(seed.angle_rad, TURN_RAD),
        LENGTH_PARTS.map(|part| part * seed.length),
        BLUR_PX,
        [0.0, f64::INFINITY],
        around(0.0, SKY_NOISES * noise),
    ]
}

/// The middle value, or the mean of the two middle ones. `None` when there are no values.
fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut values: Vec<f64> = values.collect();
    let last = values.len().checked_sub(1)?;
    let (_, &mut upper, _) = values.select_nth_unstable_by(last.div_ceil(2), f64::total_cmp);
    let (_, &mut lower, _) = values.select_nth_unstable_by(last / 2, f64::total_cmp);
    Some(f64::midpoint(lower, upper))
}

#[cfg(test)]
mod tests {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

    use proptest::prelude::*;
    use rstest::rstest;

    use super::*;

    const WIDTH: usize = 300;
    const HEIGHT: usize = 200;
    const SKY: f64 = 1000.0;
    const NOISE: f64 = 10.0;

    /// Noise that is the same on every run.
    fn noise(seed: u64) -> impl FnMut() -> f64 {
        let mut state = seed | 1;
        let mut uniform = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            #[allow(clippy::cast_precision_loss)]
            let part = (state >> 11) as f64 / (1_u64 << 53) as f64;
            part
        };
        move || (-2.0 * uniform().max(1e-12).ln()).sqrt() * (TAU * uniform()).cos()
    }

    /// Sky and noise, a blurred line from `start` to `end`, and round stars.
    fn picture(line: Option<([f64; 2], [f64; 2], f64)>, stars: &[[f64; 2]]) -> Vec<u16> {
        let mut random = noise(7);
        let blur: f64 = 0.9;
        let mut pixels = Vec::with_capacity(WIDTH * HEIGHT);
        for row in 0..HEIGHT {
            for column in 0..WIDTH {
                #[allow(clippy::cast_precision_loss)]
                let at = [column as f64, row as f64];
                let mut value = SKY + NOISE * random();
                if let Some((start, end, brightness)) = line {
                    let (run, rise) = (end[0] - start[0], end[1] - start[1]);
                    let length = run.hypot(rise);
                    let (x, y) = (at[0] - start[0], at[1] - start[1]);
                    let along = (x * run + y * rise) / length;
                    let across = (y * run - x * rise) / length;
                    let k = blur * 2.0_f64.sqrt();
                    let part = 0.5 * (libm::erf(along / k) - libm::erf((along - length) / k));
                    value +=
                        brightness * NOISE * part * (-across * across / (2.0 * blur * blur)).exp();
                }
                for star in stars {
                    let squared = (at[0] - star[0]).powi(2) + (at[1] - star[1]).powi(2);
                    value += 3000.0 * (-squared / (2.0 * 1.5 * 1.5)).exp();
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                pixels.push(value.round().clamp(0.0, 65535.0) as u16);
            }
        }
        pixels
    }

    /// The seed that describes the line from `start` to `end` exactly.
    fn seed(start: [f64; 2], end: [f64; 2]) -> Seed {
        let (run, rise) = (end[0] - start[0], end[1] - start[1]);
        Seed {
            middle: [start[0] + run / 2.0, start[1] + rise / 2.0],
            angle_rad: rise.atan2(run),
            length: run.hypot(rise),
        }
    }

    fn near(got: [f64; 2], want: [f64; 2], within: f64) -> bool {
        (got[0] - want[0]).hypot(got[1] - want[1]) < within
    }

    #[rstest]
    #[case::along_the_rows([60.0, 100.0], [180.0, 100.0])]
    #[case::down_the_columns([150.0, 40.0], [150.0, 150.0])]
    #[case::on_a_slope([60.0, 50.0], [160.0, 130.0])]
    #[case::from_right_to_left([200.0, 60.0], [90.0, 140.0])]
    #[case::short([100.0, 100.0], [118.0, 108.0])]
    fn finds_both_ends_in_the_order_of_motion(#[case] start: [f64; 2], #[case] end: [f64; 2]) {
        let pixels = picture(Some((start, end, 6.0)), &[]);

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();

        assert!(near(streak.start, start, 0.7), "{streak:?}");
        assert!(near(streak.end, end, 0.7), "{streak:?}");
    }

    #[rstest]
    #[case::moved_across([0.0, 8.0], 0.0, 1.0)]
    #[case::moved_along([15.0, 0.0], 0.0, 1.0)]
    #[case::turned([0.0, 0.0], 0.1, 1.0)]
    #[case::turned_the_other_way([0.0, 0.0], -0.1, 1.0)]
    #[case::too_short([0.0, 0.0], 0.0, 0.75)]
    #[case::too_long([0.0, 0.0], 0.0, 1.3)]
    fn finds_the_line_from_a_rough_seed(
        #[case] moved: [f64; 2],
        #[case] turned: f64,
        #[case] stretched: f64,
    ) {
        let (start, end) = ([80.0, 90.0], [200.0, 100.0]);
        let mut rough = seed(start, end);
        rough.middle = [rough.middle[0] + moved[0], rough.middle[1] + moved[1]];
        rough.angle_rad += turned;
        rough.length *= stretched;

        let streak = Streak::fit(&picture(Some((start, end, 6.0)), &[]), WIDTH, rough).unwrap();

        assert!(near(streak.start, start, 0.7), "{streak:?}");
        assert!(near(streak.end, end, 0.7), "{streak:?}");
    }

    #[rstest]
    #[case::on_the_line([[120.0, 95.0]].as_slice())]
    #[case::beside_it([[120.0, 101.0], [170.0, 92.0]].as_slice())]
    #[case::past_each_end([[72.0, 89.0], [210.0, 101.0]].as_slice())]
    fn a_bright_star_does_not_pull_the_ends(#[case] stars: &[[f64; 2]]) {
        let (start, end) = ([80.0, 90.0], [200.0, 100.0]);
        let pixels = picture(Some((start, end, 6.0)), stars);

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();

        assert!(near(streak.start, start, 1.5), "{streak:?}");
        assert!(near(streak.end, end, 1.5), "{streak:?}");
    }

    #[rstest]
    #[case::bright(6.0, 3.0, 6.0)]
    #[case::faint(2.0, 1.0, 2.0)]
    fn a_line_stands_above_the_sky(#[case] brightness: f64, #[case] low: f64, #[case] high: f64) {
        let (start, end) = ([60.0, 50.0], [160.0, 130.0]);
        let pixels = picture(Some((start, end, brightness)), &[]);

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();

        assert!((low..high).contains(&streak.strength), "{streak:?}");
    }

    #[rstest]
    #[case::sky_only([].as_slice())]
    #[case::one_star([[110.0, 90.0]].as_slice())]
    #[case::two_stars([[80.0, 66.0], [140.0, 114.0]].as_slice())]
    fn no_line_does_not_stand_above_the_sky(#[case] stars: &[[f64; 2]]) {
        let wanted = seed([60.0, 50.0], [160.0, 130.0]);

        let streak = Streak::fit(&picture(None, stars), WIDTH, wanted).unwrap();

        assert!(streak.strength < 1.0, "{streak:?}");
    }

    #[test]
    fn two_short_lines_in_a_row_are_not_one_line() {
        // Each covers a quarter of the expected line, with a gap of half of it between them.
        let first = picture(Some(([80.0, 90.0], [110.0, 90.0], 6.0)), &[]);
        let last = picture(Some(([170.0, 90.0], [200.0, 90.0], 6.0)), &[]);
        let pixels: Vec<u16> = first.iter().zip(&last).map(|(&a, &b)| a.max(b)).collect();

        let streak = Streak::fit(&pixels, WIDTH, seed([80.0, 90.0], [200.0, 90.0])).unwrap();

        assert!(streak.strength < 1.0, "{streak:?}");
    }

    // The line is 100 long, on row 100 with its middle at column 150.
    #[rstest]
    #[case::turned_too_far(0.4, [150.0, 100.0], 100.0)]
    #[case::moved_too_far(0.0, [110.0, 100.0], 100.0)]
    #[case::too_short(0.0, [150.0, 100.0], 50.0)]
    #[case::too_long(0.0, [150.0, 100.0], 260.0)]
    fn the_fit_stays_near_the_seed(
        #[case] turned: f64,
        #[case] middle: [f64; 2],
        #[case] length: f64,
    ) {
        let pixels = picture(Some(([100.0, 100.0], [200.0, 100.0], 6.0)), &[]);
        let seed = Seed {
            middle,
            angle_rad: turned,
            length,
        };

        let streak = Streak::fit(&pixels, WIDTH, seed).unwrap();

        let (run, rise) = (
            streak.end[0] - streak.start[0],
            streak.end[1] - streak.start[1],
        );
        let (got_angle, got_length) = (rise.atan2(run), run.hypot(rise));
        let got_middle = [streak.start[0] + run / 2.0, streak.start[1] + rise / 2.0];
        assert!((got_angle - turned).abs() <= 0.1501, "{streak:?}");
        assert!(
            (0.599 * length..=1.401 * length).contains(&got_length),
            "{streak:?}"
        );
        for axis in 0..2 {
            assert!(
                (got_middle[axis] - middle[axis]).abs() <= 25.01,
                "{streak:?}"
            );
        }
    }

    #[test]
    fn a_picture_with_no_noise_has_no_line() {
        let seed = seed([60.0, 50.0], [160.0, 130.0]);

        let streak = Streak::fit(&vec![1000; WIDTH * HEIGHT], WIDTH, seed).unwrap();

        assert!(streak.strength.abs() < 1e-6, "{streak:?}");
    }

    #[rstest]
    #[case::left_of_the_image([-200.0, 100.0])]
    #[case::below_it([150.0, 400.0])]
    #[case::not_a_number([f64::NAN, 100.0])]
    fn there_is_no_fit_with_no_pixels(#[case] middle: [f64; 2]) {
        let seed = Seed {
            middle,
            angle_rad: 0.0,
            length: 40.0,
        };

        assert_eq!(Streak::fit(&picture(None, &[]), WIDTH, seed), None);
    }

    // The fit can move farther than the pixels that it fits reach, and then only a part of
    // the line has any. A star there must not speak for the whole line.
    #[rstest]
    #[case::long(120.0, [145.0, 98.0])]
    #[case::a_pixel_farther(120.0, [145.0, 99.0])]
    #[case::middling(80.0, [90.0, 98.0])]
    #[case::short(40.0, [90.0, 103.0])]
    #[case::the_other_side(120.0, [145.0, 82.0])]
    fn a_star_at_the_side_is_no_streak(#[case] length: f64, #[case] star: [f64; 2]) {
        let (start, end) = ([80.0, 90.0], [80.0 + length, 90.0]);
        let pixels = picture(None, &[star]);

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end));

        assert!(streak.is_none_or(|it| it.strength < 0.5), "{streak:?}");
    }

    // The fit reads only the pixels near the seed. It sees the edge of a line that is a little
    // farther, and can tilt across it.
    #[rstest]
    #[case::long(180.0, 6.0, -11.0)]
    #[case::faint(120.0, 3.0, -11.0)]
    #[case::to_one_side(120.0, 6.0, 11.0)]
    #[case::to_the_other(120.0, 6.0, -11.0)]
    #[case::bright(120.0, 10.0, 11.0)]
    fn a_line_that_the_fit_reads_only_in_part_is_not_reported_wrong(
        #[case] length: f64,
        #[case] bright: f64,
        #[case] aside: f64,
    ) {
        let (start, end) = ([60.0, 90.0], [60.0 + length, 90.0]);
        let mut rough = seed(start, end);
        rough.middle[1] -= aside;

        let streak = Streak::fit(&picture(Some((start, end, bright)), &[]), WIDTH, rough);

        assert!(
            streak.is_none_or(
                |it| it.strength < 0.5 || near(it.start, start, 6.0) && near(it.end, end, 6.0)
            ),
            "{streak:?}"
        );
    }

    // The motion gets the direction a little wrong. Far off the image, that is many pixels, but
    // no pixel there is read by any fit.
    #[rstest]
    #[case::off_the_right([220.0, 90.0], [720.0, 90.0])]
    #[case::off_the_bottom([250.0, 90.0], [250.0, 590.0])]
    fn only_the_part_on_the_image_must_be_near_the_expected_line(
        #[case] start: [f64; 2],
        #[case] end: [f64; 2],
        #[values(0.03, -0.03)] turn: f64,
    ) {
        let exact = seed(start, end);
        let mut rough = exact;
        rough.angle_rad += turn;
        // Turned about a place that is on the image, 40 pixels along the line.
        let (was_sin, was_cos) = exact.angle_rad.sin_cos();
        let (sin, cos) = rough.angle_rad.sin_cos();
        rough.middle = [
            start[0] + 40.0 * was_cos + 210.0 * cos,
            start[1] + 40.0 * was_sin + 210.0 * sin,
        ];

        let streak = Streak::fit(&picture(Some((start, end, 6.0)), &[]), WIDTH, rough).unwrap();

        assert!(near(streak.start, start, 1.5), "{streak:?}");
        assert_eq!(streak.ends(WIDTH, HEIGHT)[1], None, "{streak:?}");
    }

    // In an image of 300 by 200.
    #[rstest]
    #[case::all_of_it([50.0, 60.0], [20.0, 10.0], [[30.0, 50.0], [70.0, 70.0]])]
    #[case::cut_at_the_right([290.0, 60.0], [18.0, 9.0], [[272.0, 51.0], [299.0, 64.5]])]
    #[case::cut_at_the_left([9.0, 60.0], [18.0, 9.0], [[0.0, 55.5], [27.0, 69.0]])]
    #[case::cut_going_backwards([9.0, 60.0], [-18.0, -9.0], [[27.0, 69.0], [0.0, 55.5]])]
    #[case::cut_at_the_bottom([50.0, 190.0], [0.0, 18.0], [[50.0, 172.0], [50.0, 199.0]])]
    #[case::along_the_first_row([50.0, 0.0], [20.0, 0.0], [[30.0, 0.0], [70.0, 0.0]])]
    fn the_part_of_a_line_on_the_image(
        #[case] middle: [f64; 2],
        #[case] half: [f64; 2],
        #[case] ends: [[f64; 2]; 2],
    ) {
        let got = on_image(middle, half, [WIDTH, HEIGHT]);

        assert!(
            near(got[0], ends[0], 1e-9) && near(got[1], ends[1], 1e-9),
            "{got:?}"
        );
    }

    #[test]
    fn the_strength_is_over_the_sky_beside_the_line() {
        // The sky farther from the line is brighter, and it is most of what the first sky
        // level comes from.
        let (start, end) = ([80.0, 90.0], [200.0, 90.0]);
        let mut pixels = picture(Some((start, end, 6.0)), &[]);
        for (index, pixel) in pixels.iter_mut().enumerate() {
            if (index / WIDTH).abs_diff(90) > 10 {
                *pixel += 30;
            }
        }

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();

        assert!((1.5..2.5).contains(&streak.strength), "{streak:?}");
    }

    #[rstest]
    #[case::no_image(0, 40.0)]
    #[case::no_columns(1, 40.0)]
    #[case::no_length(2, 0.0)]
    #[case::endless(2, f64::INFINITY)]
    #[case::fewer_pixels_than_the_fit_needs(3, 40.0)]
    fn there_is_no_fit_for_a_seed_or_image_that_makes_no_sense(
        #[case] kind: usize,
        #[case] length: f64,
    ) {
        let pixels = picture(None, &[]);
        // The last one is an image of 3 by 2 pixels.
        let (pixels, width) = [
            (&pixels[..0], WIDTH),
            (&pixels[..], 0),
            (&pixels[..], WIDTH),
            (&pixels[..6], 3),
        ][kind];
        let middle = if kind == 3 {
            [1.0, 1.0]
        } else {
            [100.0, 100.0]
        };
        // A slope, so that an endless line covers the whole image.
        let seed = Seed {
            middle,
            angle_rad: 0.5,
            length,
        };

        assert_eq!(Streak::fit(pixels, width, seed), None);
    }

    #[rstest]
    #[case::inside([10.0, 10.0], [100.0, 100.0], [true, true])]
    #[case::start_at_the_left([6.0, 10.0], [100.0, 100.0], [false, true])]
    #[case::start_just_inside([6.5, 10.0], [100.0, 100.0], [true, true])]
    #[case::start_above([10.0, 6.0], [100.0, 100.0], [false, true])]
    #[case::end_at_the_right([10.0, 10.0], [293.0, 100.0], [true, false])]
    #[case::end_just_inside([10.0, 10.0], [292.5, 192.5], [true, true])]
    #[case::end_below([10.0, 10.0], [100.0, 193.0], [true, false])]
    #[case::both_outside([-4.0, 10.0], [310.0, 100.0], [false, false])]
    fn drops_an_end_that_is_off_the_image(
        #[case] start: [f64; 2],
        #[case] end: [f64; 2],
        #[case] kept: [bool; 2],
    ) {
        let streak = Streak {
            start,
            end,
            strength: 1.0,
        };

        assert_eq!(
            streak.ends(WIDTH, HEIGHT),
            [kept[0].then_some(start), kept[1].then_some(end)]
        );
    }

    #[test]
    fn a_line_that_leaves_the_image_keeps_the_end_that_is_on_it() {
        let (start, end) = ([230.0, 100.0], [350.0, 100.0]);
        let pixels = picture(Some((start, end, 6.0)), &[]);

        let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();
        let [first, last] = streak.ends(WIDTH, HEIGHT);

        assert!(near(first.unwrap(), start, 0.7), "{streak:?}");
        assert_eq!(last, None, "{streak:?}");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(40))]

        #[test]
        fn finds_any_line_in_the_image(
            middle in (100.0..200.0_f64, 80.0..120.0_f64),
            angle in prop_oneof![Just(0.0), Just(FRAC_PI_4), Just(FRAC_PI_2), -PI..PI],
            length in 20.0..100.0_f64,
        ) {
            let half = [angle.cos() * length / 2.0, angle.sin() * length / 2.0];
            let start = [middle.0 - half[0], middle.1 - half[1]];
            let end = [middle.0 + half[0], middle.1 + half[1]];
            let pixels = picture(Some((start, end, 8.0)), &[]);

            let streak = Streak::fit(&pixels, WIDTH, seed(start, end)).unwrap();

            prop_assert!(near(streak.start, start, 1.0), "{streak:?}");
            prop_assert!(near(streak.end, end, 1.0), "{streak:?}");
        }
    }
}
