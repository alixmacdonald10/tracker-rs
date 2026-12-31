//! The saved records, one file for each day.

use std::{
    fmt, fs,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};

use tracker_orbit::{Duration, Instant};

use crate::{CatalogueError, Object, read};

/// It stops a wrong file from filling the memory. The records of one day are a few megabytes.
pub(crate) const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// A day in UTC, which is what one file of records covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    year: i32,
    month: i32,
    date: i32,
}

impl Day {
    /// The day that `time` is in.
    #[must_use]
    pub fn of(time: Instant) -> Self {
        let (year, month, date, ..) = time.as_datetime();
        Self { year, month, date }
    }

    /// The day that is `days` after this one.
    pub(crate) fn plus(self, days: f64) -> Self {
        let noon = Instant::from_datetime(self.year, self.month, self.date, 12, 0, 0.0)
            .expect("a day comes from a time, so it is a date");
        Self::of(noon + Duration::from_days(days))
    }
}

impl fmt::Display for Day {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { year, month, date } = self;
        write!(out, "{year:04}-{month:02}-{date:02}")
    }
}

/// The objects that are saved for `day`, or `None` when nothing is saved.
///
/// # Errors
/// Returns a [`CatalogueError`] when the file cannot be read or holds no element sets.
pub fn load(folder: &Path, day: Day) -> Result<Option<Vec<Object>>, CatalogueError> {
    let path = file(folder, day);
    let saved = match File::open(&path) {
        Ok(saved) => saved,
        Err(cause) if cause.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(cause) => return Err(cause.into()),
    };
    let mut bytes = Vec::new();
    saved.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    let objects = read(&String::from_utf8_lossy(&bytes));
    if bytes.len() as u64 > MAX_BYTES || objects.is_empty() {
        return Err(CatalogueError::BadCache(path));
    }
    Ok(Some(objects))
}

/// Saves `text` as the records of `day`, in place of any that are there.
///
/// # Errors
/// Returns a [`CatalogueError`] when `text` holds no element sets or cannot be written.
pub fn save(folder: &Path, day: Day, text: &str) -> Result<(), CatalogueError> {
    if read(text).is_empty() {
        return Err(CatalogueError::BadReply);
    }
    fs::create_dir_all(folder)?;
    let path = file(folder, day);
    // A file that is cut off half way must not be taken for the records.
    let part = path.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(&part, &path)?;
    Ok(())
}

fn file(folder: &Path, day: Day) -> PathBuf {
    folder.join(format!("{day}.tle"))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use rstest::rstest;

    use super::*;
    use crate::{ErrorCode, made_up_elements::three_lines};

    /// A new folder that is removed at the end of the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("tracker-cache-{}-{number}", std::process::id());
            let path = std::env::temp_dir().join(name);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            // A test that fails part way must not hide its failure behind this one.
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn time(month: i32, day: i32, hour: i32) -> Instant {
        Instant::from_datetime(2030, month, day, hour, 59, 59.0).unwrap()
    }

    fn day() -> Day {
        Day::of(time(1, 2, 3))
    }

    fn records(number: i32) -> String {
        three_lines(number, time(1, 2, 3), 1.0, 0.0)
    }

    fn numbers(folder: &Folder) -> Option<Vec<i32>> {
        let objects = load(&folder.0, day()).unwrap()?;
        Some(objects.iter().map(|object| object.number).collect())
    }

    fn code<T>(result: Result<T, CatalogueError>) -> Option<ErrorCode> {
        result.err().map(|error| error.code())
    }

    #[rstest]
    #[case::the_start_of_it(1, 2, 0, "2030-01-02")]
    #[case::the_end_of_it(1, 2, 23, "2030-01-02")]
    #[case::another_month(11, 30, 12, "2030-11-30")]
    fn names_the_day_that_a_time_is_in(
        #[case] month: i32,
        #[case] day: i32,
        #[case] hour: i32,
        #[case] name: &str,
    ) {
        assert_eq!(Day::of(time(month, day, hour)).to_string(), name);
    }

    #[rstest]
    #[case::the_same(0.0, "2030-01-02")]
    #[case::into_the_year_before(-5.0, "2029-12-28")]
    #[case::into_the_next_month(30.0, "2030-02-01")]
    fn counts_days_on_and_back(#[case] days: f64, #[case] name: &str) {
        assert_eq!(day().plus(days).to_string(), name);
    }

    #[test]
    fn nothing_saved_is_not_an_error() {
        assert_eq!(numbers(&Folder::new()), None);
    }

    #[test]
    fn gives_back_what_was_saved_and_makes_the_folder() {
        let folder = Folder::new();
        let inner = Folder(folder.0.join("not/made/yet"));

        save(&inner.0, day(), &records(3)).unwrap();

        assert_eq!(numbers(&inner), Some(vec![3]));
        assert!(inner.0.join("2030-01-02.tle").is_file());
        assert_eq!(load(&inner.0, day().plus(1.0)).unwrap().map(|_| ()), None);
    }

    #[test]
    fn a_new_save_replaces_the_old_one() {
        let folder = Folder::new();
        save(&folder.0, day(), &records(3)).unwrap();

        save(&folder.0, day(), &records(7)).unwrap();

        assert_eq!(numbers(&folder), Some(vec![7]));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
    }

    #[test]
    fn text_with_no_element_sets_is_not_saved_over_good_records() {
        let folder = Folder::new();
        save(&folder.0, day(), &records(3)).unwrap();

        let result = save(&folder.0, day(), "<html>busy</html>");

        assert_eq!(code(result), Some(ErrorCode::BadReply));
        assert_eq!(numbers(&folder), Some(vec![3]));
    }

    #[test]
    fn a_saved_file_with_no_element_sets_is_named() {
        let folder = Folder::new();
        fs::write(folder.0.join("2030-01-02.tle"), [0xff, 0x00, 0x31]).unwrap();

        let error = load(&folder.0, day()).unwrap_err();

        assert!(
            matches!(&error, CatalogueError::BadCache(path) if path.ends_with("2030-01-02.tle")),
            "{error:?}"
        );
    }

    #[rstest]
    #[case::at_the_limit(0, None)]
    #[case::past_it(1, Some(ErrorCode::BadCache))]
    fn a_file_that_is_too_large_is_refused(#[case] more: u64, #[case] refused: Option<ErrorCode>) {
        let folder = Folder::new();
        save(&folder.0, day(), &records(3)).unwrap();
        let file = File::options()
            .write(true)
            .open(folder.0.join("2030-01-02.tle"))
            .unwrap();
        file.set_len(MAX_BYTES + more).unwrap();

        assert_eq!(code(load(&folder.0, day())), refused);
    }

    #[test]
    fn a_save_that_cannot_be_finished_keeps_the_old_records() {
        let folder = Folder::new();
        save(&folder.0, day(), &records(3)).unwrap();
        // The new records are first written beside the old ones, and here they cannot be.
        fs::create_dir(folder.0.join("2030-01-02.part")).unwrap();

        let result = save(&folder.0, day(), &records(7));

        assert_eq!(code(result), Some(ErrorCode::Cache));
        assert_eq!(numbers(&folder), Some(vec![3]));
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_not_taken_as_missing() {
        let folder = Folder::new();
        let not_a_folder = folder.0.join("file");
        fs::write(&not_a_folder, "").unwrap();

        assert_eq!(code(load(&not_a_folder, day())), Some(ErrorCode::Cache));
    }

    #[test]
    fn a_folder_in_place_of_the_file_cannot_be_read_or_written() {
        let folder = Folder::new();
        fs::create_dir(folder.0.join("2030-01-02.tle")).unwrap();

        assert_eq!(code(load(&folder.0, day())), Some(ErrorCode::Cache));
        assert_eq!(
            code(save(&folder.0, day(), &records(3))),
            Some(ErrorCode::Cache)
        );
    }
}
