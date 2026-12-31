//! The grey picture that the window shows and the model reads. It follows the Python
//! prototype that made the model's training pictures.

use std::ops::RangeInclusive;

/// Sigma clipping keeps the pixels this many standard deviations from the median.
const CLIP_SIGMA: f64 = 2.0;
const CLIP_PASSES: usize = 5;
/// The part of the range that the asinh stretch keeps almost straight.
const ASINH_LINEAR: f64 = 0.0025;

/// The grey value of each pixel: the sky background removed and faint detail brought up.
#[must_use]
#[allow(
    clippy::cast_possible_truncation, // The stretched value is from 0 to 255.
    clippy::cast_sign_loss
)]
pub fn stretch(pixels: &[u16]) -> Vec<u8> {
    let mut histogram = vec![0_usize; usize::from(u16::MAX) + 1];
    for &pixel in pixels {
        histogram[usize::from(pixel)] += 1;
    }
    let background = background(&histogram);
    let brightest = pixels.iter().copied().max().unwrap_or(0);
    let range = f64::from(brightest) - background;
    let grey: Vec<u8> = (0..=u16::MAX)
        .map(|value| {
            if range <= 0.0 {
                return 0;
            }
            let scaled = (f64::from(value) - background).max(0.0) / range;
            let stretched = (scaled / ASINH_LINEAR).asinh() / (1.0 / ASINH_LINEAR).asinh();
            (stretched.min(1.0) * 255.0) as u8
        })
        .collect();
    pixels
        .iter()
        .map(|&pixel| grey[usize::from(pixel)])
        .collect()
}

/// The mean of the pixels that sigma clipping keeps, as astropy's `SigmaClip` does it.
/// `histogram` holds the number of pixels with each value.
#[allow(
    clippy::cast_possible_truncation, // The bounds are limited to pixel values.
    clippy::cast_sign_loss
)]
fn background(histogram: &[usize]) -> f64 {
    let top = histogram.len() - 1;
    let mut measured = 0..=top;
    let mut limits = 0..=top;
    for _ in 0..CLIP_PASSES {
        let (median, deviation) = median_and_deviation(histogram, &measured);
        let low = (median - CLIP_SIGMA * deviation).ceil().max(0.0) as usize;
        let high = (median + CLIP_SIGMA * deviation).floor() as usize;
        limits = low..=high.min(top);
        // A later pass does not measure a value that an earlier one removed.
        measured = low.max(*measured.start())..=high.min(*measured.end());
    }
    // astropy takes the mean inside the last limits, so a removed value can come back.
    moments(histogram, &limits).1
}

/// The number of pixels with a value in `kept`, and their mean.
fn moments(histogram: &[usize], kept: &RangeInclusive<usize>) -> (usize, f64) {
    let (count, sum) = kept.clone().fold((0, 0.0), |(count, sum), value| {
        let pixels = histogram[value];
        (count + pixels, sum + as_f64(value) * as_f64(pixels))
    });
    (count, sum / as_f64(count.max(1)))
}

/// The median and the standard deviation of the pixels with a value in `kept`.
fn median_and_deviation(histogram: &[usize], kept: &RangeInclusive<usize>) -> (f64, f64) {
    let (count, mean) = moments(histogram, kept);
    let squares: f64 = kept
        .clone()
        .map(|value| (as_f64(value) - mean).powi(2) * as_f64(histogram[value]))
        .sum();
    // With an even count the median is between the two middle pixels.
    let middle = |rank: usize| {
        let mut below = 0;
        kept.clone()
            .find(|&value| {
                below += histogram[value];
                below > rank
            })
            .map_or(0.0, as_f64)
    };
    let median = f64::midpoint(middle(count.saturating_sub(1) / 2), middle(count / 2));
    (median, (squares / as_f64(count.max(1))).sqrt())
}

/// A pixel value or a pixel count as a float.
#[allow(clippy::cast_precision_loss)] // Both are far below 2^53.
fn as_f64(number: usize) -> f64 {
    number as f64
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rstest::rstest;

    use super::*;

    // The expected values come from the astropy calls of the Python prototype.
    #[rstest]
    #[case::a_bright_outlier_needs_several_passes(
        &[100, 101, 99, 102, 98, 100, 140, 400, 20000],
        &[0, 0, 0, 1, 0, 0, 28, 95, 255]
    )]
    #[case::a_low_outlier_and_values_above_the_signed_range(
        &[0, 40000, 40002, 40004, 40006, 40010, 40030, 65535],
        &[0, 0, 0, 0, 0, 3, 14, 255]
    )]
    #[case::clipping_is_around_the_median(&[7, 7, 0, 6, 7], &[0, 0, 0, 0, 0])]
    #[case::an_even_count_has_its_median_between_two_values(
        &[84, 94, 6, 81, 72, 71, 72],
        &[231, 255, 0, 220, 0, 0, 0]
    )]
    // The mean takes every pixel inside the limits of the last pass, as astropy does.
    #[case::a_value_that_an_early_pass_removed_can_come_back(
        &[&[0; 2][..], &[303; 12], &[633; 12], &[945, 2080, 865]].concat(),
        &[&[0; 14][..], &[160; 12], &[206, 255, 198]].concat()
    )]
    #[case::a_later_pass_does_not_measure_a_removed_value(
        &[&[2294][..], &[0; 3], &[1139; 19], &[981], &[1797; 21]].concat(),
        &[&[255][..], &[0; 44]].concat()
    )]
    #[case::a_flat_image_is_black(&[7, 7, 7, 7], &[0, 0, 0, 0])]
    #[case::no_pixels(&[], &[])]
    fn matches_the_prototype(#[case] pixels: &[u16], #[case] grey: &[u8]) {
        assert_eq!(stretch(pixels), grey);
    }

    proptest! {
        #[test]
        fn a_brighter_pixel_is_never_darker(pixels in prop::collection::vec(any::<u16>(), 1..200)) {
            let mut pairs: Vec<(u16, u8)> = pixels.iter().copied().zip(stretch(&pixels)).collect();
            pairs.sort_unstable_by_key(|&(pixel, _)| pixel);
            prop_assert_eq!(pairs.len(), pixels.len());
            prop_assert!(pairs.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        }
    }
}
