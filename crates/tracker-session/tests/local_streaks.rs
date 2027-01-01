//! Analyses every local group and compares each streak with the answers of the Python
//! prototype, from `tools/streak_reference.py`.
//!
//! The images and the model are not in the repository, so this test is ignored by default. A
//! failure names the check, the group number and the image number, never a value from an image.

use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    time::Instant,
};

use tracker_session::{Measured, Model, Settings, analyse, open_folder};

/// How far a streak end can be from the answer of the prototype.
const END_TOLERANCE_PX: f64 = 10.0;
/// The prototype drops an end that is nearer than this to the edge.
const EDGE_PX: f64 = 6.0;

/// The start and the end of each streak, by the path of its image from the image folder.
type Answers = BTreeMap<String, [[f64; 2]; 2]>;

#[test]
#[ignore = "needs the local images and the model"]
fn every_local_group_gives_the_three_streaks_of_the_prototype() {
    let images = path_in("TRACKER_IMAGES");
    let settings = Settings {
        model: path_in("TRACKER_MODEL"),
        ..Settings::default()
    };
    let answers = path_in("TRACKER_REFERENCE").join("streaks.json");
    let answers = File::open(answers).expect("run tools/streak_reference.py first");
    let answers: Answers =
        serde_json::from_reader(BufReader::new(answers)).expect("a readable reference file");

    let folder = open_folder(&images).expect("a readable image folder");
    let model = Model::default();
    assert!(!folder.groups.is_empty(), "the image folder has no groups");

    let mut failures = Vec::new();
    let (mut compared, mut largest_px, mut slowest_s) = (0, 0.0_f64, 0.0_f64);
    for (group_number, group) in folder.groups.iter().enumerate() {
        let started = Instant::now();
        let analysis = match analyse(group, &settings, &model) {
            Ok(analysis) => analysis,
            Err(error) => {
                failures.push(format!("group {group_number}: code {}", error.code()));
                continue;
            }
        };
        slowest_s = slowest_s.max(started.elapsed().as_secs_f64());
        if analysis.streaks() != 3 {
            failures.push(format!(
                "group {group_number}: {} streaks",
                analysis.streaks()
            ));
        }
        for image in &analysis.images {
            let name = group[image.index].path.strip_prefix(&images);
            let name = name
                .expect("a path under the image folder")
                .to_string_lossy();
            let answer = answers
                .get(name.as_ref())
                .expect("an answer for each image");
            let (ends, largest, wrong) = differences(image, *answer);
            compared += ends;
            largest_px = largest_px.max(largest);
            failures.extend(
                wrong
                    .into_iter()
                    .map(|what| format!("group {group_number}, image {}: {what}", image.index)),
            );
        }
    }

    assert!(compared > 0, "no streak end was compared");
    assert!(failures.is_empty(), "{failures:#?}");
    // After the checks: the runner shows the output of a test that fails, and these numbers
    // come from the images.
    println!(
        "{} groups, {compared} streak ends compared, largest difference {largest_px:.1} px, \
         slowest group {slowest_s:.1} s",
        folder.groups.len()
    );
}

/// The number of ends compared, the largest difference in pixels and the names of the checks
/// that fail.
fn differences(image: &Measured, answer: [[f64; 2]; 2]) -> (usize, f64, Vec<&'static str>) {
    let mut wrong = Vec::new();
    if image.detection.is_none() {
        wrong.push("the model did not find it");
    }
    let Some(streak) = image.streak else {
        wrong.push("no streak");
        return (0, 0.0, wrong);
    };
    let inside = |value: f64, side: usize| {
        #[allow(clippy::cast_precision_loss)] // An image side is small.
        let last = side as f64 - 1.0;
        value > EDGE_PX && value < last - EDGE_PX
    };
    let (mut compared, mut largest) = (0, 0.0_f64);
    let measured = streak.ends(image.width, image.height);
    for (end, want) in measured.into_iter().zip(answer) {
        if !(inside(want[0], image.width) && inside(want[1], image.height)) {
            continue;
        }
        compared += 1;
        match end {
            Some(end) => {
                let difference = (end[0] - want[0]).hypot(end[1] - want[1]);
                largest = largest.max(difference);
                if difference.is_nan() || difference > END_TOLERANCE_PX {
                    wrong.push("an end differs");
                }
            }
            None => wrong.push("an end is taken as off the image"),
        }
    }
    (compared, largest, wrong)
}

fn path_in(variable: &str) -> PathBuf {
    let value = env::var_os(variable).unwrap_or_else(|| panic!("{variable} is not set"));
    Path::new(&value).to_path_buf()
}
