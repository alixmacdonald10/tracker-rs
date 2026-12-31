//! Runs the streak model on an image. The model is a one-class `YOLOv7` export without
//! non-maximum suppression: each output row is the middle, width and height of a box, its
//! confidence and the class score.

use std::{
    fs, io,
    panic::{self, AssertUnwindSafe},
    path::Path,
    sync::Arc,
};

// The library keeps the traits that its calls need in its prelude.
#[allow(clippy::wildcard_imports)]
use tract_onnx::prelude::{tract_ndarray::Array4, *};

use crate::{DetectError, stretch};

#[cfg(test)]
#[path = "../test-support/made_up_model.rs"]
mod made_up_model;

/// The side of the square picture that the model reads.
const SIDE: usize = 640;
/// The grey around a picture that is not square, as in the training of the model.
const PADDING: u8 = 114;
/// It stops a wrong choice of file from filling the memory.
const MAX_MODEL_BYTES: u64 = 1 << 30;
const COLUMNS: usize = 6;
/// Of two boxes that overlap more than this, only the more confident one stays.
const MAX_OVERLAP: f64 = 0.45;
/// The most boxes of one image.
const MAX_BOXES: usize = 100;

/// A box that the model reports in one image. It can be wrong.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    /// The edges, as columns and rows. The centre of the first pixel is 0.
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// From 0 to 1.
    pub confidence: f64,
}

impl Detection {
    /// The column and row of the middle.
    #[must_use]
    pub fn middle(&self) -> [f64; 2] {
        [
            f64::midpoint(self.left, self.right),
            f64::midpoint(self.top, self.bottom),
        ]
    }

    /// The width and height.
    #[must_use]
    pub fn size(&self) -> [f64; 2] {
        [self.right - self.left, self.bottom - self.top]
    }

    /// The shared area of the two boxes, as a part of the area that they cover together.
    fn overlap(&self, other: &Self) -> f64 {
        let width = (self.right.min(other.right) - self.left.max(other.left)).max(0.0);
        let height = (self.bottom.min(other.bottom) - self.top.max(other.top)).max(0.0);
        let shared = width * height;
        let area = |of: &Self| of.size()[0] * of.size()[1];
        shared / (area(self) + area(other) - shared)
    }
}

/// A picture shrunk or grown into the square that the model reads.
struct Letterbox {
    /// Row by row, `side` by `side`.
    pixels: Vec<u8>,
    /// The place of the picture in the square.
    left: usize,
    top: usize,
    /// Image pixels for each pixel of the square, across and down.
    scale: [f64; 2],
}

impl Letterbox {
    /// Keeps the shape of the picture and resizes it as `cv2.INTER_LINEAR` does.
    #[allow(
        clippy::cast_possible_truncation, // Sides are limited and values are pixel values.
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    fn new(grey: &[u8], width: usize, height: usize, side: usize) -> Self {
        let ratio = side as f64 / width.max(height) as f64;
        let fitted = |length: usize| ((length as f64 * ratio).round() as usize).clamp(1, side);
        let (new_width, new_height) = (fitted(width), fitted(height));
        let (left, top) = ((side - new_width) / 2, (side - new_height) / 2);

        // For each new column or row: the two old ones that it takes, and how much of the second.
        let samples = |new: usize, old: usize| -> Vec<(usize, usize, f64)> {
            (0..new)
                .map(|index| {
                    let at = (index as f64 + 0.5) * old as f64 / new as f64 - 0.5;
                    let at = at.clamp(0.0, (old - 1) as f64);
                    let first = at.floor() as usize;
                    (first, (first + 1).min(old - 1), at - at.floor())
                })
                .collect()
        };
        let columns = samples(new_width, width);
        let mut pixels = vec![PADDING; side * side];
        for (row, (above, below, down)) in samples(new_height, height).into_iter().enumerate() {
            for (column, &(before, after, across)) in columns.iter().enumerate() {
                let at = |x: usize, y: usize| f64::from(grey[y * width + x]);
                let upper = at(before, above) * (1.0 - across) + at(after, above) * across;
                let lower = at(before, below) * (1.0 - across) + at(after, below) * across;
                let value = upper * (1.0 - down) + lower * down;
                pixels[(row + top) * side + column + left] = value.round() as u8;
            }
        }
        Self {
            pixels,
            left,
            top,
            scale: [
                width as f64 / new_width as f64,
                height as f64 / new_height as f64,
            ],
        }
    }

    /// The boxes in `rows` with at least `confidence`, in image pixels, the best first.
    #[allow(clippy::cast_precision_loss)] // A place in the square is small.
    fn boxes(&self, rows: &[f32], confidence: f64) -> Vec<Detection> {
        let mut found: Vec<Detection> = rows
            .as_chunks::<COLUMNS>()
            .0
            .iter()
            .filter_map(|row| {
                let [x, y, width, height, score] =
                    [0, 1, 2, 3, 4].map(|column| f64::from(row[column]));
                let usable = score >= confidence
                    && width > 0.0
                    && height > 0.0
                    && [x, y, width, height, score].iter().all(|v| v.is_finite());
                // The model counts from the edge of the first pixel, not from its centre.
                let place =
                    |value: f64, offset: usize, scale: f64| (value - offset as f64) * scale - 0.5;
                usable.then(|| Detection {
                    left: place(x - width / 2.0, self.left, self.scale[0]),
                    top: place(y - height / 2.0, self.top, self.scale[1]),
                    right: place(x + width / 2.0, self.left, self.scale[0]),
                    bottom: place(y + height / 2.0, self.top, self.scale[1]),
                    confidence: score,
                })
            })
            .collect();
        found.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));

        let mut kept: Vec<Detection> = Vec::new();
        for next in found {
            if kept.len() == MAX_BOXES {
                break;
            }
            if kept.iter().all(|best| best.overlap(&next) <= MAX_OVERLAP) {
                kept.push(next);
            }
        }
        kept
    }
}

/// The streak model, ready to run.
pub struct Detector {
    model: Arc<TypedRunnableModel>,
}

impl Detector {
    /// Reads the model in the ONNX file at `path`.
    ///
    /// # Errors
    /// Returns a [`DetectError`] when the file cannot be opened or is not a streak model.
    pub fn load(path: &Path) -> Result<Self, DetectError> {
        let file = fs::metadata(path).map_err(DetectError::ModelOpen)?;
        if !file.is_file() {
            let cause = io::Error::other("it is not a file");
            return Err(DetectError::ModelOpen(cause));
        }
        if file.len() > MAX_MODEL_BYTES {
            return Err(DetectError::BadModel("the file is too large".into()));
        }
        let model = guarded(|| {
            tract_onnx::onnx()
                .model_for_path(path)?
                .with_input_fact(0, f32::fact([1, 3, SIDE, SIDE]).into())?
                .into_optimized()?
                .into_runnable()
        })
        .map_err(DetectError::BadModel)?;
        Ok(Self { model })
    }

    /// The boxes that the model reports, with at least `confidence`, the best first. `pixels`
    /// holds an image of `width` by `height`, row by row.
    ///
    /// # Errors
    /// Returns a [`DetectError`] when the model fails or its answer has another shape.
    pub fn detect(
        &self,
        width: usize,
        height: usize,
        pixels: &[u16],
        confidence: f64,
    ) -> Result<Vec<Detection>, DetectError> {
        if width == 0 || height == 0 || pixels.len() != width * height {
            return Ok(Vec::new());
        }
        let square = Letterbox::new(&stretch(pixels), width, height, SIDE);
        let input = input_of(&square.pixels, SIDE);
        let output = guarded(|| self.model.run(tvec!(Tensor::from(input).into())))
            .map_err(DetectError::ModelRun)?;
        let rows = output
            .first()
            .and_then(|answer| answer.to_plain_array_view::<f32>().ok())
            .filter(|answer| answer.ndim() == 3 && answer.shape()[2] == COLUMNS)
            .ok_or_else(|| DetectError::BadModel("its answer is not a list of boxes".into()))?;
        let rows: Vec<f32> = rows.iter().copied().collect();
        Ok(square.boxes(&rows, confidence))
    }
}

/// The tensor that the model reads: three colours, each from 0 to 1, row by row. A grey
/// picture has the same value in each colour.
fn input_of(square: &[u8], side: usize) -> Array4<f32> {
    Array4::from_shape_fn((1, 3, side, side), |(_, _, row, column)| {
        f32::from(square[row * side + column]) / 255.0
    })
}

/// Runs a call into the model library, which can panic on a damaged file.
fn guarded<T>(call: impl FnOnce() -> TractResult<T>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(call))
        .map_err(|_| "the model library stopped on it".to_owned())?
        .map_err(|cause| format!("{cause:#}"))
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    use rstest::rstest;

    use super::{made_up_model, *};
    use crate::ErrorCode;

    /// Made-up pixels. The expected values of the resize cases come from `cv2`.
    fn pattern(width: usize, height: usize) -> Vec<u8> {
        (0..width * height)
            .map(|index| {
                let row = index / width;
                u8::try_from((37 * index + 11 * row * row) % 256).unwrap()
            })
            .collect()
    }

    /// The part of the square that holds the picture, row by row.
    fn picture_part(square: &Letterbox, side: usize, width: usize, height: usize) -> Vec<u8> {
        (square.top..square.top + height)
            .flat_map(|row| {
                let start = row * side + square.left;
                square.pixels[start..start + width].to_vec()
            })
            .collect()
    }

    #[rstest]
    #[case::wider_and_grown(5, 3, 8, (8, 5), &[
        0, 16, 39, 62, 85, 109, 132, 148, 78, 94, 111, 70, 61, 84, 108, 124, 196, 212, 219, 82,
        26, 49, 72, 88, 173, 189, 206, 165, 108, 35, 49, 65, 158, 174, 197, 220, 163, 27, 34, 50,
    ])]
    #[case::shrunk(9, 9, 4, (4, 4), &[
        78, 161, 85, 72, 112, 164, 23, 106, 164, 51, 74, 158, 72, 155, 206, 66,
    ])]
    #[case::taller_and_grown(3, 5, 8, (5, 8), &[
        0, 15, 37, 59, 74, 53, 68, 90, 113, 127, 115, 130, 152, 174, 189, 45, 60, 82, 104, 119,
        62, 77, 99, 121, 136, 166, 180, 202, 225, 240, 138, 152, 175, 197, 212, 108, 123, 145,
        167, 182,
    ])]
    fn resizes_as_cv2_does(
        #[case] width: usize,
        #[case] height: usize,
        #[case] side: usize,
        #[case] size: (usize, usize),
        #[case] expected: &[u8],
    ) {
        let square = Letterbox::new(&pattern(width, height), width, height, side);

        let made = picture_part(&square, side, size.0, size.1);
        // `cv2` rounds its weights, so a value can differ by one.
        let far: Vec<_> = made
            .iter()
            .zip(expected)
            .filter(|(a, b)| a.abs_diff(**b) > 1)
            .collect();
        assert!(far.is_empty(), "{made:?}");
        assert_eq!(made.len(), expected.len());
    }

    #[rstest]
    #[case::wide(4, 2, [0, 2])]
    #[case::tall(2, 4, [2, 0])]
    fn puts_grey_around_a_picture_that_is_not_square(
        #[case] width: usize,
        #[case] height: usize,
        #[case] corner: [usize; 2],
    ) {
        let square = Letterbox::new(&vec![200; width * height], width, height, 8);

        assert_eq!([square.left, square.top], corner);
        assert_eq!(square.scale, [0.5, 0.5]);
        let count = |wanted| {
            square
                .pixels
                .iter()
                .map(|&v| usize::from(v == wanted))
                .sum::<usize>()
        };
        // The grey of the training is 114.
        assert_eq!([count(200), count(114)], [32, 32]);
        assert_eq!(square.pixels[0], 114);
        assert_eq!(square.pixels[63], 114);
    }

    #[test]
    fn the_model_reads_three_colours_from_0_to_1_row_by_row() {
        let input = input_of(&[0, 51, 102, 255], 2);

        assert_eq!(input.shape(), [1, 3, 2, 2]);
        for colour in 0..3 {
            let values = [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(y, x)| input[[0, colour, y, x]]);
            assert_eq!(values, [0.0, 0.2, 0.4, 1.0]);
        }
    }

    /// A square for an image twice as large, set 10 across and 20 down.
    fn square() -> Letterbox {
        Letterbox {
            pixels: Vec::new(),
            left: 10,
            top: 20,
            scale: [2.0, 4.0],
        }
    }

    #[test]
    fn a_box_is_given_in_image_pixels() {
        let found = square().boxes(&[100.0, 200.0, 40.0, 60.0, 0.8, 1.0], 0.3);

        assert_eq!(
            found,
            [Detection {
                left: 139.5,
                top: 599.5,
                right: 219.5,
                bottom: 839.5,
                confidence: f64::from(0.8_f32),
            }]
        );
        assert_eq!(found[0].middle(), [179.5, 719.5]);
        assert_eq!(found[0].size(), [80.0, 240.0]);
    }

    #[rstest]
    #[case::at_the_limit([100.0, 100.0, 10.0, 10.0, 0.5], 1)]
    #[case::below_it([100.0, 100.0, 10.0, 10.0, 0.499], 0)]
    #[case::no_width([100.0, 100.0, 0.0, 10.0, 0.9], 0)]
    #[case::no_height([100.0, 100.0, 10.0, 0.0, 0.9], 0)]
    #[case::not_a_place([f32::NAN, 100.0, 10.0, 10.0, 0.9], 0)]
    #[case::not_a_score([100.0, 100.0, 10.0, 10.0, f32::NAN], 0)]
    #[case::endless([100.0, 100.0, f32::INFINITY, 10.0, 0.9], 0)]
    fn leaves_out_a_row_that_is_not_a_box(#[case] row: [f32; 5], #[case] count: usize) {
        let rows: Vec<f32> = row.into_iter().chain([1.0]).collect();

        assert_eq!(square().boxes(&rows, 0.5).len(), count);
    }

    #[rstest]
    // Two boxes of 10 by 10. A shift of 4 leaves them 6 / 14 shared, and 3 leaves 7 / 13.
    #[case::the_same_place(0.0, 1)]
    #[case::mostly_shared(3.0, 1)]
    #[case::less_than_the_limit(4.0, 2)]
    #[case::apart(30.0, 2)]
    fn keeps_the_more_confident_of_two_boxes_in_one_place(
        #[case] shift: f32,
        #[case] count: usize,
    ) {
        let rows = [
            [100.0, 100.0, 10.0, 10.0, 0.6, 1.0],
            [100.0 + shift, 100.0, 10.0, 10.0, 0.9, 1.0],
        ]
        .concat();

        let found = square().boxes(&rows, 0.3);

        assert_eq!(found.len(), count);
        assert_eq!(found[0].confidence, f64::from(0.9_f32));
    }

    #[test]
    fn two_boxes_apart_across_and_down_share_nothing() {
        let rows = [
            [100.0, 100.0, 10.0, 10.0, 0.6, 1.0],
            [200.0, 200.0, 10.0, 10.0, 0.9, 1.0],
        ]
        .concat();

        assert_eq!(square().boxes(&rows, 0.3).len(), 2);
    }

    #[test]
    fn keeps_no_more_than_the_limit_of_boxes() {
        let rows: Vec<f32> = (0..150_u8)
            .flat_map(|index| [f32::from(index) * 50.0, 100.0, 10.0, 10.0, 0.9, 1.0])
            .collect();

        assert_eq!(square().boxes(&rows, 0.3).len(), 100);
    }

    /// A file in the temporary folder, removed at the end of the test.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(bytes: &[u8]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("tracker-model-{}-{number}.onnx", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    /// A made-up model file that answers `values`, shaped as `shape`.
    fn model(shape: &[usize], values: &[f32]) -> TempFile {
        TempFile::new(&made_up_model::model_bytes(shape, values))
    }

    #[test]
    fn runs_a_model_and_places_its_boxes_on_the_image() {
        let file = model(&[1, 1, 6], &[320.0, 320.0, 64.0, 32.0, 0.9, 1.0]);
        let detector = Detector::load(&file.0).unwrap();

        // 1280 by 640 goes into the square at half size, 160 rows down.
        let found = detector
            .detect(1280, 640, &vec![0; 1280 * 640], 0.3)
            .unwrap();

        assert_eq!(found.len(), 1);
        assert_eq!(found[0].middle(), [639.5, 319.5]);
        assert_eq!(found[0].size(), [128.0, 64.0]);
    }

    #[rstest]
    #[case::no_pixels(0, 0, 0)]
    #[case::too_few_pixels(10, 10, 99)]
    fn finds_nothing_in_an_image_that_makes_no_sense(
        #[case] width: usize,
        #[case] height: usize,
        #[case] count: usize,
    ) {
        let file = model(&[1, 1, 6], &[320.0, 320.0, 64.0, 32.0, 0.9, 1.0]);
        let detector = Detector::load(&file.0).unwrap();

        let found = detector
            .detect(width, height, &vec![0; count], 0.3)
            .unwrap();

        assert_eq!(found, []);
    }

    #[rstest]
    #[case::too_few_columns(&[1, 2, 5])]
    #[case::too_few_axes(&[2, 6])]
    fn refuses_a_model_that_does_not_answer_with_boxes(#[case] shape: &[usize]) {
        let file = model(shape, &vec![0.5; shape.iter().product()]);
        let detector = Detector::load(&file.0).unwrap();

        let answer = detector.detect(4, 4, &[0; 16], 0.3);

        assert!(
            matches!(answer, Err(DetectError::BadModel(_))),
            "{answer:?}"
        );
    }

    fn load_error(path: &Path) -> ErrorCode {
        match Detector::load(path) {
            Ok(_) => panic!("the model loaded"),
            Err(error) => error.code(),
        }
    }

    #[test]
    fn a_missing_file_is_not_opened() {
        let missing = std::env::temp_dir().join("tracker-no-such-model.onnx");

        assert_eq!(load_error(&missing), ErrorCode::ModelOpen);
        assert_eq!(load_error(&std::env::temp_dir()), ErrorCode::ModelOpen);
    }

    #[rstest]
    #[case::empty(&[])]
    #[case::text(b"not a model")]
    #[case::cut_off(&[0x3a, 0xff, 0x7f])]
    fn a_file_that_is_not_a_model_is_refused(#[case] bytes: &[u8]) {
        assert_eq!(load_error(&TempFile::new(bytes).0), ErrorCode::BadModel);
    }

    #[test]
    fn a_very_large_file_is_refused_before_it_is_read() {
        let file = TempFile::new(&[]);
        // A file with no blocks of its own, so the test writes nothing.
        let handle = fs::File::options().write(true).open(&file.0).unwrap();
        handle.set_len((1 << 30) + 1).unwrap();

        let error = Detector::load(&file.0).map(drop);

        assert!(
            matches!(&error, Err(DetectError::BadModel(why)) if why.contains("too large")),
            "{error:?}"
        );
    }
}
