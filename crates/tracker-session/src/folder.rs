//! Finds and reads the images in a folder.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use tracker_image::{Image, ImageError};

use crate::{Group, ImageFile, SessionError, Unread, group};

/// It stops a wrong choice, such as a home folder, from being read for hours.
const MAX_ENTRIES: usize = 10_000;

/// A file or a subfolder that could not be read.
#[derive(Debug)]
pub struct Unreadable {
    pub path: PathBuf,
    pub cause: Unread,
}

/// What an entry of a folder is.
enum Kind {
    Folder,
    LinkedFolder,
    File,
}

/// What one folder holds.
#[derive(Debug)]
pub struct Folder {
    pub groups: Vec<Group>,
    pub unreadable: Vec<Unreadable>,
}

/// Reads every FITS file in `folder` and its subfolders, and groups the images.
///
/// # Errors
/// Returns a [`SessionError`] when the folder cannot be listed or is too large. A file that
/// cannot be read is not an error here: it is in [`Folder::unreadable`].
pub fn open_folder(folder: &Path) -> Result<Folder, SessionError> {
    let (paths, mut unreadable) = find_images(folder, MAX_ENTRIES)?;
    let mut images = Vec::new();
    for path in paths {
        match Image::open(&path) {
            Ok(image) => images.push(ImageFile::new(path, &image)),
            Err(cause) => unreadable.push(Unreadable {
                path,
                cause: cause.into(),
            }),
        }
    }
    unreadable.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Folder {
        groups: group(images),
        unreadable,
    })
}

/// The FITS files under `root`, and the subfolders that cannot be listed.
fn find_images(root: &Path, limit: usize) -> Result<(Vec<PathBuf>, Vec<Unreadable>), SessionError> {
    let mut folders = vec![root.to_path_buf()];
    let (mut images, mut unreadable, mut seen) = (Vec::new(), Vec::new(), 0);
    while let Some(folder) = folders.pop() {
        let entries = match list(&folder) {
            Ok(entries) => entries,
            Err(cause) if folder == root => return Err(cause.into()),
            Err(cause) => {
                unreadable.push(Unreadable {
                    path: folder,
                    cause: ImageError::Open(cause).into(),
                });
                continue;
            }
        };
        seen += entries.len();
        if seen > limit {
            return Err(SessionError::TooLarge { limit });
        }
        for (path, kind) in entries {
            let hidden = path
                .file_name()
                .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."));
            if hidden {
                continue;
            }
            match kind {
                Kind::Folder => folders.push(path),
                Kind::LinkedFolder => unreadable.push(Unreadable {
                    path,
                    cause: Unread::LinkedFolder,
                }),
                Kind::File if is_fits(&path) => images.push(path),
                Kind::File => {}
            }
        }
    }
    Ok((images, unreadable))
}

/// The path and the kind of each entry in `folder`. A linked folder is its own kind, because
/// the search does not follow it: a link could make the search go round for ever.
fn list(folder: &Path) -> io::Result<Vec<(PathBuf, Kind)>> {
    fs::read_dir(folder)?
        .map(|entry| {
            let entry = entry?;
            let (path, found) = (entry.path(), entry.file_type()?);
            let kind = if found.is_dir() {
                Kind::Folder
            } else if found.is_symlink() && path.is_dir() {
                Kind::LinkedFolder
            } else {
                Kind::File
            };
            Ok((path, kind))
        })
        .collect()
}

fn is_fits(path: &Path) -> bool {
    path.extension().is_some_and(|suffix| {
        ["fit", "fits", "fts"]
            .iter()
            .any(|fits| suffix.eq_ignore_ascii_case(fits))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_a_folder_with_more_entries_than_the_limit() {
        let root = std::env::temp_dir().join(format!("tracker-limit-{}", std::process::id()));
        fs::create_dir_all(root.join("below")).unwrap();
        fs::write(root.join("a.txt"), []).unwrap();
        fs::write(root.join("below/b.txt"), []).unwrap();

        // Three entries: the subfolder and the two files.
        let at_the_limit = find_images(&root, 3).map(drop);
        let past_the_limit = find_images(&root, 2).map(drop);
        fs::remove_dir_all(&root).unwrap();

        assert!(at_the_limit.is_ok(), "{at_the_limit:?}");
        assert!(matches!(
            past_the_limit,
            Err(SessionError::TooLarge { limit: 2 })
        ));
    }
}
