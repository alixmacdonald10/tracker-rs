//! Every header and pixel in this file is made up.

mod common;

use std::{io::Cursor, path::Path};

use proptest::prelude::*;
use rstest::rstest;
use satkit::Instant;
use tracker_image::{ErrorCode, Image, ImageError, SkyPosition};

use common::separation_deg;

const BLOCK: usize = 2880;

/// A header as keyword and raw value text, so that a test can break one card.
#[derive(Clone)]
struct Header(Vec<(String, String)>);

impl Header {
    fn valid() -> Self {
        let cards = [
            ("SIMPLE", "T"),
            ("BITPIX", "16"),
            ("NAXIS", "2"),
            ("NAXIS1", "3"),
            ("NAXIS2", "2"),
            ("BZERO", "32768.0"),
            ("BSCALE", "1.0"),
            ("DATE-OBS", "'2030-01-02T03:04:05.125'"),
            ("EXPTIME", "10.5"),
            ("OBSLAT", "'10.5'"),
            ("OBSLON", "'20.25'"),
            ("OBSALT", "'300'"),
            ("CTYPE1", "'RA---TAN'"),
            ("CTYPE2", "'DEC--TAN'"),
            ("CRPIX1", "1.0"),
            ("CRPIX2", "1.0"),
            ("CRVAL1", "150.0"),
            ("CRVAL2", "2.0"),
            ("CD1_1", "-0.001"),
            ("CD2_2", "0.001"),
        ];
        Self(
            cards
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        )
    }

    fn set(mut self, key: &str, value: impl Into<String>) -> Self {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(card) => card.1 = value.into(),
            None => self.0.push((key.to_owned(), value.into())),
        }
        self
    }

    fn remove(mut self, key: &str) -> Self {
        self.0.retain(|(k, _)| k != key);
        self
    }

    fn file(&self, pixels: &[u16]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (key, value) in &self.0 {
            let card = if value.starts_with('\'') {
                format!("{key:<8}= {value:<20}")
            } else {
                format!("{key:<8}= {value:>20}")
            };
            bytes.extend(format!("{card:<80}").into_bytes());
        }
        bytes.extend(format!("{:<80}", "END").into_bytes());
        bytes.resize(bytes.len().next_multiple_of(BLOCK), b' ');
        for &pixel in pixels {
            bytes.extend((pixel ^ 0x8000).to_be_bytes());
        }
        bytes.resize(bytes.len().next_multiple_of(BLOCK), 0);
        bytes
    }
}

fn read(header: &Header) -> Result<Image, ImageError> {
    Image::read(Cursor::new(header.file(&[0; 6])))
}

fn image(header: &Header) -> Image {
    let result = read(header);
    assert!(result.is_ok(), "{result:?}");
    result.unwrap()
}

#[test]
fn reads_unsigned_pixels_row_by_row() {
    let pixels = [0, 1, 32_767, 32_768, 65_534, 65_535];

    let image = Image::read(Cursor::new(Header::valid().file(&pixels))).unwrap();

    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(image.pixels, pixels);
}

#[test]
fn reads_start_exposure_and_site() {
    let image = image(&Header::valid());

    assert_eq!(
        image.start,
        Instant::from_datetime(2030, 1, 2, 3, 4, 5.125).unwrap()
    );
    assert!((image.exposure_s - 10.5).abs() < 1e-12);
    assert!((image.site.latitude_deg - 10.5).abs() < 1e-12);
    assert!((image.site.longitude_deg - 20.25).abs() < 1e-12);
    assert!((image.site.altitude_m - 300.0).abs() < 1e-12);
}

#[test]
fn reads_a_start_time_with_seven_fraction_digits() {
    let header = Header::valid().set("DATE-OBS", "'2030-01-02T03:04:05.1234560'");

    let start = image(&header).start;

    assert_eq!(
        start,
        Instant::from_datetime(2030, 1, 2, 3, 4, 5.123_456).unwrap()
    );
}

#[test]
fn reads_the_other_site_keywords_and_wraps_an_east_longitude() {
    let header = Header::valid()
        .remove("OBSLAT")
        .remove("OBSLON")
        .remove("OBSALT")
        .set("SITELAT", "'-33.5'")
        .set("STELONG", "'350.25'")
        .set("ELEVATIO", "'1200'");

    let site = image(&header).site;

    assert!((site.latitude_deg - -33.5).abs() < 1e-12);
    assert!((site.longitude_deg - -9.75).abs() < 1e-12);
    assert!((site.altitude_m - 1200.0).abs() < 1e-12);
}

#[rstest]
#[case::no_start_time(Header::valid().remove("DATE-OBS"), ErrorCode::MissingKeyword)]
#[case::bad_start_time(Header::valid().set("DATE-OBS", "'02/01/2030'"), ErrorCode::BadKeyword)]
#[case::no_exposure(Header::valid().remove("EXPTIME"), ErrorCode::MissingKeyword)]
#[case::zero_exposure(Header::valid().set("EXPTIME", "0.0"), ErrorCode::BadKeyword)]
#[case::negative_exposure(Header::valid().set("EXPTIME", "-1.0"), ErrorCode::BadKeyword)]
#[case::no_site(Header::valid().remove("OBSLAT"), ErrorCode::MissingKeyword)]
#[case::latitude_past_the_pole(Header::valid().set("OBSLAT", "'90.5'"), ErrorCode::BadKeyword)]
#[case::longitude_past_a_turn(Header::valid().set("OBSLON", "'360.5'"), ErrorCode::BadKeyword)]
#[case::altitude_in_orbit(Header::valid().set("OBSALT", "'400000'"), ErrorCode::BadKeyword)]
#[case::site_is_not_a_number(Header::valid().set("OBSLAT", "'north'"), ErrorCode::BadKeyword)]
#[case::site_is_not_finite(Header::valid().set("OBSLAT", "'NaN'"), ErrorCode::BadKeyword)]
#[case::three_dimensions(Header::valid().set("NAXIS", "3").set("NAXIS3", "1"), ErrorCode::UnsupportedPixels)]
#[case::eight_bit_pixels(Header::valid().set("BITPIX", "8"), ErrorCode::UnsupportedPixels)]
#[case::signed_pixels(Header::valid().remove("BZERO"), ErrorCode::UnsupportedPixels)]
#[case::scaled_pixels(Header::valid().set("BSCALE", "2.0"), ErrorCode::UnsupportedPixels)]
#[case::no_columns(Header::valid().set("NAXIS1", "0"), ErrorCode::UnsupportedPixels)]
#[case::too_wide(Header::valid().set("NAXIS1", "8193"), ErrorCode::UnsupportedPixels)]
#[case::absurdly_wide(Header::valid().set("NAXIS1", "999999999999999999"), ErrorCode::UnsupportedPixels)]
// The header library rejects these two itself.
#[case::negative_width(Header::valid().set("NAXIS1", "-3"), ErrorCode::NotFits)]
#[case::no_height(Header::valid().remove("NAXIS2"), ErrorCode::NotFits)]
#[case::sides_that_overflow_when_multiplied(
    Header::valid().set("NAXIS1", "999999999999999999").set("NAXIS2", "999999999999999999"),
    ErrorCode::UnsupportedPixels
)]
#[case::sine_projection(Header::valid().set("CTYPE1", "'RA---SIN'"), ErrorCode::UnsupportedProjection)]
#[case::mixed_projections(Header::valid().set("CTYPE2", "'DEC--TPV'"), ErrorCode::UnsupportedProjection)]
#[case::turned_pole(Header::valid().set("LONPOLE", "0.0"), ErrorCode::UnsupportedProjection)]
#[case::high_order_distortion(
    Header::valid().set("CTYPE1", "'RA---TPV'").set("CTYPE2", "'DEC--TPV'").set("PV1_11", "0.1"),
    ErrorCode::UnsupportedProjection
)]
#[case::no_reference_value(Header::valid().remove("CRVAL1"), ErrorCode::MissingKeyword)]
#[case::no_matrix(Header::valid().remove("CD1_1").remove("CD2_2"), ErrorCode::MissingKeyword)]
fn rejects_a_bad_header(#[case] header: Header, #[case] code: ErrorCode) {
    let result = read(&header);

    assert_eq!(result.map(|_| ()).map_err(|error| error.code()), Err(code));
}

#[rstest]
#[case::empty(Vec::new(), ErrorCode::NotFits)]
#[case::not_fits(b"GIF89a and then nothing useful".to_vec(), ErrorCode::NotFits)]
#[case::header_cut_short(Header::valid().file(&[0; 6])[..400].to_vec(), ErrorCode::NotFits)]
#[case::pixels_cut_short(Header::valid().file(&[0; 6])[..BLOCK + 6].to_vec(), ErrorCode::Truncated)]
fn rejects_a_broken_file(#[case] bytes: Vec<u8>, #[case] code: ErrorCode) {
    let result = Image::read(Cursor::new(bytes));

    assert_eq!(result.map(|_| ()).map_err(|error| error.code()), Err(code));
}

#[test]
fn reports_a_file_that_does_not_exist() {
    let result = Image::open(Path::new("no-such-file.fit"));

    assert_eq!(
        result.map(|_| ()).map_err(|error| error.code()),
        Err(ErrorCode::Open)
    );
}

fn tan_rotated_near_ra_zero() -> Header {
    Header::valid()
        .set("CRPIX1", "100.5")
        .set("CRPIX2", "200.25")
        .set("CRVAL1", "0.05")
        .set("CRVAL2", "35.0")
        .set("CD1_1", "-0.0008")
        .set("CD1_2", "0.0003")
        .set("CD2_1", "0.0002")
        .set("CD2_2", "0.0009")
}

fn tpv_with_distortion() -> Header {
    let cards = [
        ("CTYPE1", "'RA---TPV'"),
        ("CTYPE2", "'DEC--TPV'"),
        ("CRPIX1", "512"),
        ("CRPIX2", "512"),
        ("CRVAL1", "210.0"),
        ("CRVAL2", "-12.5"),
        ("CD1_1", "-0.0005"),
        ("CD1_2", "0.00001"),
        ("CD2_1", "0.00002"),
        ("CD2_2", "0.0005"),
        ("PV1_0", "0.001"),
        ("PV1_1", "1.002"),
        ("PV1_2", "0.003"),
        ("PV1_3", "0.004"),
        ("PV1_4", "0.02"),
        ("PV1_7", "0.5"),
        ("PV2_0", "-0.002"),
        ("PV2_1", "0.998"),
        ("PV2_2", "-0.001"),
        ("PV2_3", "0.002"),
        ("PV2_5", "0.01"),
        ("PV2_10", "0.3"),
    ];
    cards.iter().fold(Header::valid(), |header, (key, value)| {
        header.set(key, *value)
    })
}

fn tan_near_pole() -> Header {
    Header::valid()
        .set("CRVAL1", "120.0")
        .set("CRVAL2", "88.0")
        .set("CD1_1", "-0.01")
        .set("CD2_2", "0.01")
}

#[test]
fn a_right_ascension_just_below_zero_does_not_become_360() {
    let header = Header::valid().set("CRVAL1", "-1.0E-15");

    let sky = image(&header).wcs.pixel_to_sky(0.0, 0.0);

    assert!((0.0..360.0).contains(&sky.ra_deg), "{sky:?}");
}

/// The expected values come from astropy for these made-up headers.
#[rstest]
#[case(tan_rotated_near_ra_zero(), (0.0, 0.0), (0.074_143_073_307, 34.800_773_419_061))]
#[case(tan_rotated_near_ra_zero(), (99.5, 199.25), (0.05, 35.0))]
#[case(tan_rotated_near_ra_zero(), (1000.0, 50.0), (359.115_453_846_621, 35.042_191_831_374))]
#[case(tan_rotated_near_ra_zero(), (-20.0, 400.0), (0.240_591_660_044, 35.156_625_374_305))]
#[case(tpv_with_distortion(), (0.0, 0.0), (210.268_280_675_073, -12.762_527_436_545))]
#[case(tpv_with_distortion(), (511.0, 511.0), (210.001_024_287_441, -12.501_999_998_064))]
#[case(tpv_with_distortion(), (1023.0, 0.0), (209.725_769_662_142, -12.750_349_261_490))]
#[case(tpv_with_distortion(), (700.0, 900.0), (209.909_387_152_286, -12.303_978_629_886))]
#[case(tan_near_pole(), (0.0, 0.0), (120.0, 88.0))]
#[case(tan_near_pole(), (300.0, 400.0), (356.336_789_136_730, 86.406_866_706_312))]
fn maps_a_pixel_to_the_sky_as_astropy_does(
    #[case] header: Header,
    #[case] pixel: (f64, f64),
    #[case] expected: (f64, f64),
) {
    let sky = image(&header).wcs.pixel_to_sky(pixel.0, pixel.1);

    let expected = SkyPosition {
        ra_deg: expected.0,
        dec_deg: expected.1,
    };
    assert!(
        separation_deg(sky, expected) < 1e-9,
        "{sky:?} is not {expected:?}"
    );
}

proptest! {
    /// A tangent plane puts a point `r` from the centre at the sky angle `atan(r)`.
    #[test]
    fn a_tangent_plane_keeps_the_angle_from_its_centre(
        ra in 0.0..360.0_f64,
        dec in -89.0..89.0_f64,
        scale in 1e-4..1e-2_f64,
        turn in 0.0..std::f64::consts::TAU,
        x in -2000.0..2000.0_f64,
        y in -2000.0..2000.0_f64,
    ) {
        let header = Header::valid()
            .set("CRVAL1", format!("{ra:.12}"))
            .set("CRVAL2", format!("{dec:.12}"))
            .set("CD1_1", format!("{:.14}", -scale * turn.cos()))
            .set("CD1_2", format!("{:.14}", scale * turn.sin()))
            .set("CD2_1", format!("{:.14}", scale * turn.sin()))
            .set("CD2_2", format!("{:.14}", scale * turn.cos()));

        let sky = image(&header).wcs.pixel_to_sky(x, y);

        let centre = SkyPosition { ra_deg: ra, dec_deg: dec };
        let expected = (scale * x.hypot(y)).to_radians().atan().to_degrees();
        prop_assert!((separation_deg(sky, centre) - expected).abs() < 1e-6);
        prop_assert!((0.0..360.0).contains(&sky.ra_deg));
        prop_assert!((-90.0..=90.0).contains(&sky.dec_deg));
    }
}
