//! The streak model, kept from one analysis to the next.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use tracker_image::{DetectError, Detector};

/// The file that a model came from. A change of any part means another model.
#[derive(PartialEq)]
struct Source {
    path: PathBuf,
    modified: SystemTime,
    bytes: u64,
}

/// Keeps the loaded model until the path or the file changes.
#[derive(Default)]
pub struct Model(Mutex<Option<(Source, Arc<Detector>)>>);

impl Model {
    /// The model in the file at `path`. It reads the file only when it does not hold it yet.
    ///
    /// # Errors
    /// Returns a [`DetectError`] when the file cannot be opened or is not a streak model.
    pub fn load(&self, path: &Path) -> Result<Arc<Detector>, DetectError> {
        let file = fs::metadata(path).map_err(DetectError::ModelOpen)?;
        let source = Source {
            path: path.to_path_buf(),
            modified: file.modified().map_err(DetectError::ModelOpen)?,
            bytes: file.len(),
        };
        // Held during the load, so that an analysis at start-up waits and does not load again.
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((from, detector)) = &*kept
            && *from == source
        {
            return Ok(Arc::clone(detector));
        }
        let detector = Arc::new(Detector::load(path)?);
        *kept = Some((source, Arc::clone(&detector)));
        Ok(detector)
    }
}

#[cfg(test)]
mod tests {
    use std::{fs::File, sync::Barrier, thread, time::Duration};

    use rstest::rstest;

    use super::*;
    use crate::{made_up_model, temporary_folder::TempFolder};

    /// A made-up model file in a folder of its own.
    fn file(folder: &TempFolder, name: &str) -> PathBuf {
        let path = folder.0.join(name);
        let answer = [320.0, 320.0, 46.0, 36.0, 0.9, 1.0];
        fs::write(&path, made_up_model::model_bytes(&[1, 1, 6], &answer)).unwrap();
        path
    }

    fn set_modified(path: &Path, to: SystemTime) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(to).unwrap();
    }

    #[test]
    fn the_same_file_is_loaded_once() {
        let folder = TempFolder::new();
        let path = file(&folder, "a.onnx");
        let model = Model::default();

        let first = model.load(&path).unwrap();
        let second = model.load(&path).unwrap();

        assert!(Arc::ptr_eq(&first, &second));
    }

    // The start-up load can still run when Analyse is pressed.
    #[test]
    fn two_loads_at_once_load_once() {
        let folder = TempFolder::new();
        let path = file(&folder, "a.onnx");

        // One race can miss the fault when other tests run beside it, so run many.
        for _ in 0..50 {
            let model = Model::default();
            let start = Barrier::new(2);
            let load = || {
                start.wait();
                model.load(&path).unwrap()
            };

            let (first, second) = thread::scope(|scope| {
                let other = scope.spawn(load);
                (load(), other.join().unwrap())
            });

            assert!(Arc::ptr_eq(&first, &second));
        }
    }

    #[test]
    fn another_path_is_another_model() {
        let folder = TempFolder::new();
        let (a, b) = (file(&folder, "a.onnx"), file(&folder, "b.onnx"));
        // Equal in all but the path.
        set_modified(&b, fs::metadata(&a).unwrap().modified().unwrap());
        let model = Model::default();

        let first = model.load(&a).unwrap();
        let second = model.load(&b).unwrap();

        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[rstest]
    #[case::time(3600, 0)]
    #[case::length(0, 2)]
    fn a_changed_file_is_loaded_again(#[case] later_s: u64, #[case] longer: usize) {
        let folder = TempFolder::new();
        let path = file(&folder, "a.onnx");
        let written = fs::metadata(&path).unwrap().modified().unwrap();
        let model = Model::default();
        let first = model.load(&path).unwrap();

        let mut bytes = fs::read(&path).unwrap();
        // A field that the format does not know, so the file is still a model.
        if longer > 0 {
            bytes.extend([0x78, 0x00]);
        }
        fs::write(&path, bytes).unwrap();
        set_modified(&path, written + Duration::from_secs(later_s));
        let second = model.load(&path).unwrap();

        assert!(!Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn a_failed_load_is_tried_again() {
        let folder = TempFolder::new();
        let path = folder.0.join("a.onnx");
        let model = Model::default();
        assert!(matches!(model.load(&path), Err(DetectError::ModelOpen(_))));
        fs::write(&path, b"not a model").unwrap();
        assert!(matches!(model.load(&path), Err(DetectError::BadModel(_))));

        file(&folder, "a.onnx");

        assert!(model.load(&path).is_ok());
    }

    #[test]
    fn a_file_that_went_away_is_not_served_from_memory() {
        let folder = TempFolder::new();
        let path = file(&folder, "a.onnx");
        let model = Model::default();
        model.load(&path).unwrap();

        fs::remove_file(&path).unwrap();

        assert!(matches!(model.load(&path), Err(DetectError::ModelOpen(_))));
    }
}
