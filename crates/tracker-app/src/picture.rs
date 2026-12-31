//! The picture of an image for the screen.

use image::{Rgba, RgbaImage, imageops};
use tracker_session::stretch;

/// The longest side of a picture. A larger one costs memory and shows no more on screen.
const MAX_SIDE: u32 = 2048;

/// The stretched picture of `pixels`, row by row from the top, as the model sees it.
#[allow(clippy::cast_possible_truncation)] // The reader limits each side of an image.
pub fn picture(width: usize, height: usize, pixels: &[u16]) -> RgbaImage {
    let grey = stretch(pixels);
    // GPUI takes BGRA. The three colours of a grey are equal, so the order does not matter.
    let full = RgbaImage::from_fn(width as u32, height as u32, |x, y| {
        let value = grey[y as usize * width + x as usize];
        Rgba([value, value, value, 255])
    });
    let longest = full.width().max(full.height());
    if longest <= MAX_SIDE {
        return full;
    }
    let smaller = |side: u32| (side * MAX_SIDE / longest).max(1);
    imageops::thumbnail(&full, smaller(full.width()), smaller(full.height()))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn keeps_the_rows_in_file_order() {
        // 3 by 2, with the one bright pixel at the right end of the second row.
        let made = picture(3, 2, &[10, 11, 10, 11, 10, 900]);

        assert_eq!(made.dimensions(), (3, 2));
        assert_eq!(made.get_pixel(2, 1), &Rgba([255, 255, 255, 255]));
        assert_eq!(made.get_pixel(0, 0), &Rgba([0, 0, 0, 255]));
    }

    #[rstest]
    #[case::at_the_limit(2048, 2, (2048, 2))]
    #[case::wide(4096, 6, (2048, 3))]
    #[case::tall(6, 4096, (3, 2048))]
    #[case::very_thin(8192, 1, (2048, 1))]
    fn shrinks_only_a_large_image(
        #[case] width: usize,
        #[case] height: usize,
        #[case] size: (u32, u32),
    ) {
        assert_eq!(
            picture(width, height, &vec![0; width * height]).dimensions(),
            size
        );
    }
}
