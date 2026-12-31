//! Checks that the local images fall into the right groups.
//!
//! The local folder holds one group in each subfolder. The images are not in the repository, so
//! this test is ignored by default. A failure names a group number, never a value from an image.

use std::{collections::BTreeSet, env, path::PathBuf};

use tracker_session::open_folder;

#[test]
#[ignore = "needs the local images"]
fn each_subfolder_is_one_group() {
    let images: PathBuf = env::var_os("TRACKER_IMAGES")
        .expect("TRACKER_IMAGES is not set")
        .into();
    let subfolders = std::fs::read_dir(&images)
        .expect("a readable image folder")
        .filter(|entry| entry.as_ref().is_ok_and(|entry| entry.path().is_dir()))
        .count();
    assert!(subfolders > 0, "the image folder has no subfolders");

    let folder = open_folder(&images).expect("a readable image folder");

    let codes: Vec<_> = folder
        .unreadable
        .iter()
        .map(|file| file.cause.code())
        .collect();
    assert!(codes.is_empty(), "files that cannot be read: {codes:?}");
    let sizes: Vec<usize> = folder.groups.iter().map(Vec::len).collect();
    println!("{subfolders} subfolders, group sizes {sizes:?}");
    assert_eq!(folder.groups.len(), subfolders, "group sizes {sizes:?}");
    for (number, group) in folder.groups.iter().enumerate() {
        let parents: BTreeSet<_> = group.iter().map(|image| image.path.parent()).collect();
        assert!(parents.len() == 1, "group {number} mixes subfolders");
        assert!(group.len() >= 3, "group {number} has fewer than 3 images");
    }
}
