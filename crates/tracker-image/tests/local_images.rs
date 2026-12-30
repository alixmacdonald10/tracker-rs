//! Compares every local image with the answers from `tools/reference.py`.
//!
//! The images are not in the repository, so this test is ignored by default.
//! A failure names the check and the image number, never a value from an image.

mod common;

use std::{
    collections::BTreeMap,
    env, fs,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use tracker_image::{Image, SkyPosition};

use common::separation_deg;

const SKY_TOLERANCE_ARCSEC: f64 = 0.001;
const TIME_TOLERANCE_S: f64 = 2e-6;

#[derive(Deserialize)]
struct Expected {
    width: usize,
    height: usize,
    pixel_sum: u64,
    pixel_ordered_sum: u64,
    latitude_deg: f64,
    longitude_deg: f64,
    altitude_m: f64,
    start_unix_s: f64,
    exposure_s: f64,
    /// Column, row, right ascension and declination.
    sky: Vec<[f64; 4]>,
}

#[test]
#[ignore = "needs the local images"]
fn every_local_image_matches_the_python_reference() {
    let images = folder("TRACKER_IMAGES");
    let reference = folder("TRACKER_REFERENCE").join("images.json");
    let reference = File::open(reference).expect("run tools/reference.py first");
    let expected: BTreeMap<String, Expected> =
        serde_json::from_reader(BufReader::new(reference)).expect("a readable reference file");

    let mut found = Vec::new();
    find_fits(&images, &images, &mut found);
    found.sort();
    assert!(!found.is_empty(), "the image folder has no FITS files");
    assert!(
        found.iter().eq(expected.keys()),
        "the folder and the reference differ: run tools/reference.py again"
    );

    let mut failures = Vec::new();
    let mut largest_arcsec = 0.0_f64;
    for (number, (name, want)) in expected.iter().enumerate() {
        match Image::open(&images.join(name)) {
            Ok(image) => {
                let arcsec = sky_difference_arcsec(&image, want);
                largest_arcsec = largest_arcsec.max(arcsec);
                failures.extend(
                    differences(&image, want, arcsec)
                        .into_iter()
                        .map(|what| format!("image {number}: {what} differs")),
                );
            }
            Err(error) => failures.push(format!("image {number}: {:?}", error.code())),
        }
    }

    println!(
        "{} images checked; largest sky difference {largest_arcsec:.1e} arcsec",
        expected.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

fn folder(variable: &str) -> PathBuf {
    env::var_os(variable)
        .unwrap_or_else(|| panic!("{variable} is not set"))
        .into()
}

/// Adds every FITS file under `directory` to `found`, as a path from `root`.
fn find_fits(root: &Path, directory: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(directory).expect("a readable image folder") {
        let path = entry.expect("a readable entry").path();
        if path.is_dir() {
            find_fits(root, &path, found);
        } else if path.extension().is_some_and(|suffix| {
            ["fit", "fits", "fts"]
                .iter()
                .any(|fits| suffix.eq_ignore_ascii_case(fits))
        }) {
            let name = path.strip_prefix(root).expect("a path under the root");
            found.push(name.to_string_lossy().into_owned());
        }
    }
}

/// The largest sky difference. A position that is not a number counts as infinitely wrong.
fn sky_difference_arcsec(image: &Image, want: &Expected) -> f64 {
    want.sky
        .iter()
        .map(|&[x, y, ra_deg, dec_deg]| {
            let expected = SkyPosition { ra_deg, dec_deg };
            separation_deg(image.wcs.pixel_to_sky(x, y), expected) * 3600.0
        })
        .map(|arcsec| {
            if arcsec.is_nan() {
                f64::INFINITY
            } else {
                arcsec
            }
        })
        .fold(0.0, f64::max)
}

/// The names of the checks that fail.
fn differences(image: &Image, want: &Expected, sky_arcsec: f64) -> Vec<&'static str> {
    let close = |a: f64, b: f64, tolerance: f64| (a - b).abs() <= tolerance;
    let (mut sum, mut ordered_sum) = (0_u64, 0_u64);
    for (order, &pixel) in (1_u64..).zip(&image.pixels) {
        sum += u64::from(pixel);
        ordered_sum = ordered_sum.wrapping_add(order.wrapping_mul(u64::from(pixel)));
    }
    let checks = [
        (
            "size",
            (image.width, image.height) == (want.width, want.height),
        ),
        ("pixel values", sum == want.pixel_sum),
        ("pixel order", ordered_sum == want.pixel_ordered_sum),
        (
            "latitude",
            close(image.site.latitude_deg, want.latitude_deg, 1e-9),
        ),
        (
            "longitude",
            close(image.site.longitude_deg, want.longitude_deg, 1e-9),
        ),
        (
            "altitude",
            close(image.site.altitude_m, want.altitude_m, 1e-9),
        ),
        (
            "start time",
            close(
                image.start.as_unixtime(),
                want.start_unix_s,
                TIME_TOLERANCE_S,
            ),
        ),
        ("exposure", close(image.exposure_s, want.exposure_s, 1e-9)),
        ("sky position", sky_arcsec <= SKY_TOLERANCE_ARCSEC),
    ];
    checks
        .iter()
        .filter(|(_, passed)| !passed)
        .map(|&(what, _)| what)
        .collect()
}
