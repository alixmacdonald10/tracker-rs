//! The whole analysis of a made-up group, with a made-up model. Every header and pixel in this
//! file is made up.

#[path = "../../tracker-image/test-support/made_up_model.rs"]
mod made_up_model;

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use rstest::rstest;
use tracker_session::{AnalyseError, ErrorCode, ImageFile, Settings, analyse, open_folder};

const SIDE: usize = 640;
/// The model says that there is a box of 46 by 36 in the middle of every picture.
const ANSWER: [f32; 6] = [320.0, 320.0, 46.0, 36.0, 0.9, 1.0];

/// A new folder that is removed at the end of the test.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("tracker-analyse-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A test that fails part way must not hide its failure behind this one.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A 640 by 640 image with a line of 40 by 30 in its middle, `second` seconds after a time.
/// The telescope points `point` columns and rows further on, so the line moves on the sky.
fn fits(second: u32, point: [f64; 2]) -> Vec<u8> {
    let date = format!("'2030-01-02T03:04:{second:02}'");
    let side = SIDE.to_string();
    let [reference_column, reference_row] = point.map(|moved| format!("{}", 320.0 - moved));
    let cards = [
        ("SIMPLE", "T"),
        ("BITPIX", "16"),
        ("NAXIS", "2"),
        ("NAXIS1", &side),
        ("NAXIS2", &side),
        ("BZERO", "32768.0"),
        ("DATE-OBS", &date),
        ("EXPTIME", "10.0"),
        ("OBSLAT", "'10.5'"),
        ("OBSLON", "'20.25'"),
        ("OBSALT", "'300'"),
        ("CTYPE1", "'RA---TAN'"),
        ("CTYPE2", "'DEC--TAN'"),
        ("CRPIX1", &reference_column),
        ("CRPIX2", &reference_row),
        ("CRVAL1", "150.0"),
        ("CRVAL2", "2.0"),
        ("CD1_1", "-0.001"),
        ("CD2_2", "0.001"),
    ];
    let mut bytes: Vec<u8> = cards
        .iter()
        .flat_map(|(key, value)| format!("{:<80}", format!("{key:<8}= {value:>20}")).into_bytes())
        .chain(format!("{:<80}", "END").into_bytes())
        .collect();
    bytes.resize(2880, b' ');
    for row in 0..SIDE {
        for column in 0..SIDE {
            #[allow(clippy::cast_precision_loss)]
            let (right, down) = (column as f64 - 319.5, row as f64 - 319.5);
            let along = (right * 40.0 + down * 30.0) / 50.0;
            let across = (down * 40.0 - right * 30.0) / 50.0;
            // A sky with a fixed pattern as its noise.
            let mut value =
                1000.0 + f64::from(u32::try_from((column * 7 + row * 13) % 23).unwrap());
            if along.abs() <= 25.0 {
                value += 120.0 * (-across * across / 2.0).exp();
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let stored = (value.round() as u16) ^ 0x8000;
            bytes.extend_from_slice(&stored.to_be_bytes());
        }
    }
    bytes.resize(bytes.len().next_multiple_of(2880), 0);
    bytes
}

/// A group of three images, and the settings for a made-up model.
struct Night {
    folder: TempFolder,
    group: Vec<ImageFile>,
    settings: Settings,
}

impl Night {
    fn new() -> Self {
        let folder = TempFolder::new();
        // 20 s apart. The line of 10 s is 40 by 30, so the object moves 80 by 60 between them.
        let pointings = [
            ("a", 0, [0.0, 0.0]),
            ("b", 20, [80.0, 60.0]),
            ("c", 40, [160.0, 120.0]),
        ];
        for (name, second, point) in pointings {
            fs::write(folder.0.join(format!("{name}.fit")), fits(second, point)).unwrap();
        }
        let model = folder.0.join("made-up.onnx");
        fs::write(&model, made_up_model::model_bytes(&[1, 1, 6], &ANSWER)).unwrap();
        let mut groups = open_folder(&folder.0).unwrap().groups;
        assert_eq!(groups.len(), 1);
        let settings = Settings {
            confidence: 0.3,
            model,
        };
        Self {
            group: groups.remove(0),
            folder,
            settings,
        }
    }

    fn code(&self) -> Option<u32> {
        analyse(&self.group, &self.settings)
            .err()
            .map(|error| error.code())
    }
}

#[test]
fn finds_a_streak_in_each_image() {
    let night = Night::new();

    let analysis = analyse(&night.group, &night.settings).unwrap();

    assert_eq!(analysis.streaks(), 3);
    for (number, image) in analysis.images.iter().enumerate() {
        assert_eq!(image.index, number);
        let middle = image.detection.unwrap().middle();
        assert!((middle[0] - 319.5).abs() < 0.01 && (middle[1] - 319.5).abs() < 0.01);
        let streak = image.streak.unwrap();
        assert!((streak.start[0] - 299.5).abs() < 1.0, "{streak:?}");
        assert!((streak.end[1] - 334.5).abs() < 1.0, "{streak:?}");
    }
}

#[test]
fn the_confidence_of_the_settings_reaches_the_model() {
    let mut night = Night::new();
    night.settings.confidence = 0.95;

    let analysis = analyse(&night.group, &night.settings).unwrap();

    assert_eq!(analysis.streaks(), 0);
}

#[rstest]
#[case::none(0)]
#[case::two(2)]
fn a_small_group_is_not_analysed(#[case] images: usize) {
    let mut night = Night::new();
    night.group.truncate(images);

    assert_eq!(night.code(), Some(ErrorCode::TooFewImages as u32));
}

#[test]
fn a_missing_model_file_is_named() {
    let mut night = Night::new();
    night.settings.model = night.folder.0.join("no-such.onnx");

    let error = analyse(&night.group, &night.settings).unwrap_err();

    // The code of the image crate for a model that cannot be opened.
    assert_eq!(error.code(), 1008);
    assert!(matches!(&error, AnalyseError::Model { path, .. } if path == &night.settings.model));
}

#[test]
fn an_image_that_went_away_is_numbered() {
    let night = Night::new();
    fs::remove_file(night.folder.0.join("b.fit")).unwrap();

    let error = analyse(&night.group, &night.settings).unwrap_err();

    assert!(
        matches!(error, AnalyseError::Image { number: 2, .. }),
        "{error:?}"
    );
    assert_eq!(error.code(), ErrorCode::ImageChanged as u32);
}
