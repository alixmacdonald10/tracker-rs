//! Every header and pixel in this file is made up.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use tracker_session::{ErrorCode, Folder, ImageError, SessionError, Unread, open_folder};

/// A new empty folder that is removed at the end of the test.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("tracker-{}-{number}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A test that fails part way must not hide its failure behind this one.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A 100 by 80 image of 10 s, taken `second` seconds after a made-up time.
fn fits(second: u32) -> Vec<u8> {
    sized_fits(second, 100, 80)
}

fn sized_fits(second: u32, width: usize, height: usize) -> Vec<u8> {
    let date = format!("'2030-01-02T03:{:02}:{:02}'", 4 + second / 60, second % 60);
    let (columns, rows) = (width.to_string(), height.to_string());
    let cards = [
        ("SIMPLE", "T"),
        ("BITPIX", "16"),
        ("NAXIS", "2"),
        ("NAXIS1", &columns),
        ("NAXIS2", &rows),
        ("BZERO", "32768.0"),
        ("DATE-OBS", &date),
        ("EXPTIME", "10.0"),
        ("OBSLAT", "'10.5'"),
        ("OBSLON", "'20.25'"),
        ("OBSALT", "'300'"),
        ("CTYPE1", "'RA---TAN'"),
        ("CTYPE2", "'DEC--TAN'"),
        ("CRPIX1", "50.0"),
        ("CRPIX2", "40.0"),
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
    bytes.resize(2880 + (width * height * 2).next_multiple_of(2880), 0x80);
    bytes
}

fn open(folder: &Path) -> Folder {
    let result = open_folder(folder);
    assert!(result.is_ok(), "{result:?}");
    result.unwrap()
}

fn paths(folder: &Folder) -> Vec<Vec<PathBuf>> {
    folder
        .groups
        .iter()
        .map(|group| group.iter().map(|image| image.path.clone()).collect())
        .collect()
}

#[test]
fn groups_the_images_in_the_folder_and_below_it() {
    let folder = TempFolder::new();
    let third = folder.write("deeper/still/c.FTS", &fits(40));
    let first = folder.write("a.fits", &fits(0));
    let second = folder.write("deeper/b.fit", &fits(20));

    let opened = open(&folder.0);

    assert_eq!(paths(&opened), [vec![first, second, third]]);
    assert!(opened.unreadable.is_empty());
}

#[test]
fn takes_the_pointing_and_the_field_from_the_header() {
    let folder = TempFolder::new();
    folder.write("a.fits", &fits(0));

    let image = &open(&folder.0).groups[0][0];

    // The reference pixel is one half pixel from the middle in each direction.
    assert!((image.centre.ra_deg - 150.0).abs() < 0.001, "{image:?}");
    assert!((image.centre.dec_deg - 2.0).abs() < 0.001, "{image:?}");
    // The shorter side has 79 steps of 0.001 degrees from the first row to the last.
    assert!((image.field_deg - 0.079).abs() < 1e-6, "{image:?}");
}

#[test]
fn the_field_of_a_tall_image_is_its_width() {
    let folder = TempFolder::new();
    folder.write("a.fits", &sized_fits(0, 80, 100));

    let image = &open(&folder.0).groups[0][0];

    assert!((image.field_deg - 0.079).abs() < 1e-6, "{image:?}");
}

#[test]
fn the_pause_is_counted_from_the_end_of_the_exposure() {
    let folder = TempFolder::new();
    // 65 s from start to start, and 55 s after the 10 s exposure ends.
    folder.write("a.fits", &fits(0));
    folder.write("b.fits", &fits(65));

    assert_eq!(open(&folder.0).groups.len(), 1);
}

#[test]
fn passes_over_other_files_and_hidden_files() {
    let folder = TempFolder::new();
    folder.write("notes.txt", b"not an image");
    folder.write("fits", b"a name without an extension");
    folder.write("._a.fits", b"a macOS side file");
    folder.write(".hidden/a.fits", &fits(0));

    let opened = open(&folder.0);

    assert!(opened.groups.is_empty());
    assert!(opened.unreadable.is_empty(), "{:?}", opened.unreadable);
}

#[test]
fn lists_a_damaged_file_and_still_reads_the_rest() {
    let folder = TempFolder::new();
    let good = folder.write("good.fits", &fits(0));
    let bad = folder.write("bad.fits", b"not a FITS file");

    let opened = open(&folder.0);

    assert_eq!(paths(&opened), [vec![good]]);
    assert_eq!(opened.unreadable.len(), 1);
    assert_eq!(opened.unreadable[0].path, bad);
    assert!(matches!(
        opened.unreadable[0].cause,
        Unread::Image(ImageError::NotFits(_))
    ));
}

#[cfg(unix)]
#[test]
fn lists_a_subfolder_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;

    let folder = TempFolder::new();
    let good = folder.write("good.fits", &fits(0));
    folder.write("closed/a.fits", &fits(20));
    let closed = folder.0.join("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();

    let opened = open(&folder.0);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();

    assert_eq!(paths(&opened), [vec![good]]);
    assert_eq!(opened.unreadable.len(), 1);
    assert_eq!(opened.unreadable[0].path, closed);
    assert!(matches!(
        opened.unreadable[0].cause,
        Unread::Image(ImageError::Open(_))
    ));
}

#[cfg(unix)]
#[test]
fn lists_what_cannot_be_read_in_path_order() {
    use std::os::unix::fs::PermissionsExt;

    let folder = TempFolder::new();
    // The search finds the closed folder before any file is read.
    let file = folder.write("a.fits", b"not a FITS file");
    folder.write("z/a.fits", &fits(0));
    let closed = folder.0.join("z");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();

    let opened = open(&folder.0);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();

    let listed: Vec<_> = opened.unreadable.iter().map(|each| &each.path).collect();
    assert_eq!(listed, [&file, &closed]);
}

#[cfg(unix)]
#[test]
fn reads_a_linked_file_and_lists_a_linked_folder() {
    use std::os::unix::fs::symlink;

    let elsewhere = TempFolder::new();
    let target = elsewhere.write("a.fits", &fits(0));
    let folder = TempFolder::new();
    let link = folder.0.join("link.fits");
    symlink(&target, &link).unwrap();
    // A link back to the folder would be followed for ever.
    let again = folder.0.join("again.fits");
    symlink(&folder.0, &again).unwrap();
    // A hidden link stays hidden.
    symlink(&elsewhere.0, folder.0.join(".hidden")).unwrap();

    let opened = open(&folder.0);

    assert_eq!(paths(&opened), [vec![link]]);
    assert_eq!(opened.unreadable.len(), 1, "{:?}", opened.unreadable);
    assert_eq!(opened.unreadable[0].path, again);
    assert!(matches!(opened.unreadable[0].cause, Unread::LinkedFolder));
    assert_eq!(opened.unreadable[0].cause.code(), 2003);
}

#[test]
fn an_unread_image_keeps_the_code_of_the_reader() {
    assert_eq!(Unread::Image(ImageError::Truncated).code(), 1007);
}

#[test]
fn a_folder_that_does_not_exist_is_an_error() {
    let folder = TempFolder::new();

    let result = open_folder(&folder.0.join("missing"));

    assert_eq!(
        result.map(drop).map_err(|error| error.code()),
        Err(ErrorCode::Folder)
    );
}

/// Other code tells the errors apart by these numbers, so they never change.
#[test]
fn error_codes_keep_their_numbers() {
    assert_eq!(ErrorCode::Folder as u32, 2001);
    assert_eq!(ErrorCode::TooLarge as u32, 2002);
    assert_eq!(ErrorCode::LinkedFolder as u32, 2003);
    assert_eq!(
        SessionError::TooLarge { limit: 1 }.code(),
        ErrorCode::TooLarge
    );
}
