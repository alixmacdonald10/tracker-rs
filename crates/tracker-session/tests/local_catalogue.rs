//! Looks for the object of every local group in the saved catalogue records. It must be the
//! one that the header names, and no other object must take its place when it is removed.
//!
//! The images, the model and the records are not in the repository, so this test is ignored by
//! default. Download the records with the app first. A failure names the check and the group
//! number, never a value from an image or a record.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use tracker_catalogue::read;
use tracker_session::{Identification, Search, Settings, analyse, identify, open_folder};

/// A new folder that is removed at the end of the test.
struct TempFolder(PathBuf);

impl TempFolder {
    fn new() -> Self {
        let name = format!("tracker-local-catalogue-{}", std::process::id());
        let path = env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("a temporary folder");
        Self(path)
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // A test that fails part way must not hide its failure behind this one.
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "needs the local images, the model and downloaded records"]
fn every_local_group_is_the_object_that_its_header_names() {
    let settings = Settings {
        model: path_in("TRACKER_MODEL"),
        catalogue: path_in("TRACKER_CATALOGUE"),
        ..Settings::default()
    };
    let folder = open_folder(&path_in("TRACKER_IMAGES")).expect("a readable image folder");
    assert!(!folder.groups.is_empty(), "the image folder has no groups");

    let mut failures = Vec::new();
    let (mut worst_arcsec, mut worst_percent) = (0.0_f64, 0.0_f64);
    for (number, group) in folder.groups.iter().enumerate() {
        let mut fail = |what: &str| failures.push(format!("group {number}: {what}"));
        let analysis = match analyse(group, &settings) {
            Ok(analysis) => analysis,
            Err(error) => {
                fail(&format!("analysis code {}", error.code()));
                continue;
            }
        };
        let search = match identify(&analysis, &settings) {
            Some(Identification::Searched(search)) => search,
            Some(Identification::NoCatalogue(_)) => {
                fail("no records for its day: press Download in the app");
                continue;
            }
            Some(Identification::BadCatalogue(_, error)) => {
                fail(&format!("catalogue code {}", error.code() as u32));
                continue;
            }
            None => {
                fail("no streak");
                continue;
            }
        };
        let Some(matched) = search.matched() else {
            fail("no match");
            continue;
        };
        if !matched
            .designator
            .eq_ignore_ascii_case(&object_of(&group[0].path))
        {
            fail("the match is not the object of the header");
            continue;
        }
        worst_arcsec = worst_arcsec.max(matched.position_arcmin * 60.0);
        worst_percent = worst_percent.max(matched.motion_percent);

        let without = TempFolder::new();
        remove(matched.number, &search, &settings.catalogue, &without.0);
        let settings = Settings {
            catalogue: without.0.clone(),
            ..settings.clone()
        };
        match identify(&analysis, &settings) {
            Some(Identification::Searched(search)) if search.matched().is_none() => {}
            _ => fail("without its object, it is not unknown"),
        }
    }

    assert!(failures.is_empty(), "{failures:#?}");
    // After the checks: the runner shows the output of a test that fails.
    println!(
        "{} groups matched, largest position difference {worst_arcsec:.0} arcseconds, largest \
         motion difference {worst_percent:.2} percent",
        folder.groups.len()
    );
}

/// Copies the records of the day of `search` from `catalogue` to `to`, without one object.
fn remove(number: i32, search: &Search, catalogue: &Path, to: &Path) {
    let name = format!("{}.tle", search.day);
    let text = fs::read_to_string(catalogue.join(&name)).expect("readable records");
    let lines: Vec<&str> = text.lines().collect();
    let kept: String = lines
        .chunks(3)
        .filter(|set| {
            read(&set.join("\n"))
                .iter()
                .all(|object| object.number != number)
        })
        .flat_map(|set| set.iter().flat_map(|line| [line, "\n"]))
        .collect();
    assert!(read(&kept).iter().all(|object| object.number != number));
    fs::write(to.join(&name), kept).expect("a writable temporary folder");
}

/// The `OBJECT` card of the file, which is the answer and never an input.
fn object_of(path: &Path) -> String {
    let bytes = fs::read(path).expect("a readable image");
    bytes
        .chunks(80)
        .map(String::from_utf8_lossy)
        .take_while(|card| !card.starts_with("END "))
        .find_map(|card| {
            let value = card.strip_prefix("OBJECT  =")?;
            Some(value.split('\'').nth(1)?.trim().to_owned())
        })
        .expect("an OBJECT card")
}

fn path_in(variable: &str) -> PathBuf {
    let value = env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set"));
    Path::new(&value).to_path_buf()
}
