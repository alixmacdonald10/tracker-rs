//! The Analyse button, what it says, the two switches and the marks on the picture.

use std::{error::Error, path::Path, sync::Arc};

use gpui::{Context, Div, Task, div, prelude::*, px, rgb};
use tracker_session::{
    Analysis, Measured, Model, OrbitFit, Settings, analyse, fit_orbits, identify, images_used,
    place,
};

use super::{
    Picture, ToggleBox, ToggleCatalogue, ToggleStreak, Tracker,
    candidates::Catalogue,
    theme::{Mark, SECONDARY, button, disabled_button, toggle},
};
use crate::overlay::{Overlay, overlay};

// TODO: read the settings from a file in a standard directory (on macOS
// `~/Library/Application Support/tracker/`), not from the folder that the app runs from.
const SETTINGS_FILE: &str = "tracker.toml";
/// The most room for what the analysis says. Longer text scrolls.
const STATUS_MAX_HEIGHT: f32 = 160.0;

/// The analysis of one group.
pub(super) enum Run {
    /// Dropping the task drops the result. Work that has started still runs to its end.
    Running {
        _task: Task<()>,
    },
    Done(Analysis, Catalogue, Vec<OrbitFit>),
    Failed(String),
}

/// What the Analyse button can do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Press {
    /// It is the next thing to do, so it stands out.
    Next,
    /// The group has its result, and can be analysed again.
    Again,
    Off,
}

impl Tracker {
    /// The group whose analysis runs now.
    fn analysing(&self) -> Option<usize> {
        self.analyses
            .iter()
            .find(|(_, run)| matches!(run, Run::Running { .. }))
            .map(|(&group, _)| group)
    }

    /// Analyses the shown group, unless it is too small or an analysis runs.
    pub(super) fn start_analysis(&mut self, cx: &mut Context<Self>) {
        let images = self.shown_group().to_vec();
        if images_used(images.len()).is_none() || self.analysing().is_some() {
            return;
        }
        let group = self.shown.group;
        let model = Arc::clone(&self.model);
        let made = cx.background_executor().spawn(async move {
            let settings = load_settings()?;
            let analysis =
                analyse(&images, &settings, &model).map_err(|cause| full_text(&cause))?;
            let found = identify(&analysis, &settings);
            let orbits = fit_orbits(&analysis);
            Ok::<_, String>((analysis, found, orbits))
        });
        let task = cx.spawn(async move |this, cx| {
            let made = made.await;
            // An error here means that the window is closed, so there is nothing to show.
            let _ = this.update(cx, |this, cx| {
                let run = match made {
                    Ok((analysis, found, orbits)) => {
                        Run::Done(analysis, Catalogue::Found(found), orbits)
                    }
                    Err(why) => Run::Failed(why),
                };
                this.analyses.insert(group, run);
                this.reveal_globe();
                cx.notify();
            });
        });
        self.analyses.insert(group, Run::Running { _task: task });
        cx.notify();
    }

    /// The button, and above it what the analysis of the shown group says.
    pub(super) fn analyse_panel(&self, cx: &mut Context<Self>) -> Div {
        let count = self.shown_group().len();
        let busy = self.analysing();
        let run = self.analyses.get(&self.shown.group);
        let lines = status(count, run, busy);
        let press = match analyse_state(count, run, busy) {
            Press::Off => disabled_button("Analyse", "A").into_any_element(),
            state => button("analyse", "Analyse", "A", state == Press::Next)
                .on_click(cx.listener(|this, _, _, cx| this.start_analysis(cx)))
                .into_any_element(),
        };
        // The button is below the text, so that it does not move when the text changes.
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .p_3()
            .child(
                div()
                    .id(("status", self.shown.group))
                    .max_h(px(STATUS_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .text_xs()
                    .text_color(rgb(SECONDARY))
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
            .child(press)
    }

    /// The three switches for what is drawn on the picture.
    pub(super) fn switches(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .gap_1()
            .px_3()
            .py_2()
            .child(
                toggle("boxes", Mark::Box, "Box", "B", self.show_boxes).on_click(
                    cx.listener(|this, _, window, cx| this.toggle_box(&ToggleBox, window, cx)),
                ),
            )
            .child(
                toggle("streaks", Mark::Streak, "Streak", "S", self.show_streaks).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.toggle_streak(&ToggleStreak, window, cx);
                    }),
                ),
            )
            .child(
                toggle("places", Mark::Place, "Catalogue", "C", self.show_catalogue).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.toggle_catalogue(&ToggleCatalogue, window, cx);
                    }),
                ),
            )
    }

    pub(super) fn toggle_catalogue(
        &mut self,
        _: &ToggleCatalogue,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show_catalogue = !self.show_catalogue;
        cx.notify();
    }

    pub(super) fn toggle_box(
        &mut self,
        _: &ToggleBox,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show_boxes = !self.show_boxes;
        cx.notify();
    }

    pub(super) fn toggle_streak(
        &mut self,
        _: &ToggleStreak,
        _: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.show_streaks = !self.show_streaks;
        cx.notify();
    }

    /// The analysis of the shown group, when it is done.
    pub(super) fn shown_analysis(&self) -> Option<&Analysis> {
        match self.analyses.get(&self.shown.group) {
            Some(Run::Done(analysis, ..)) => Some(analysis),
            _ => None,
        }
    }

    /// The marks of the shown image, as far as the switches show them. There is nothing to
    /// draw them on until the picture is ready.
    pub(super) fn marks(&self) -> Option<impl IntoElement> {
        let Some(Picture::Ready { size, shot, .. }) = self.pictures.get(&self.shown.image) else {
            return None;
        };
        let measured = self
            .shown_analysis()?
            .images
            .iter()
            .find(|image| image.index == self.shown.image);
        let catalogue = self
            .shown_match()
            .filter(|_| self.show_catalogue)
            .and_then(|found| place(shot, &found.orbit));
        let mut marks = marks_of(*size, measured, catalogue);
        marks.detection = marks.detection.filter(|_| self.show_boxes);
        marks.streak = marks.streak.filter(|_| self.show_streaks);
        Some(overlay(marks))
    }

    /// Whether the analysis of the shown group left out the shown image.
    pub(super) fn not_used(&self) -> bool {
        self.shown_analysis().is_some_and(|analysis| {
            analysis
                .images
                .iter()
                .all(|image| image.index != self.shown.image)
        })
    }
}

/// The marks of an image of `size` columns and rows. `measured` is `None` for an image that the
/// analysis did not use: it has no box and no streak, but the catalogue still places the object.
fn marks_of(
    size: [usize; 2],
    measured: Option<&Measured>,
    catalogue: Option<[[f64; 2]; 2]>,
) -> Overlay {
    let [width, height] = size;
    Overlay {
        width,
        height,
        detection: measured.and_then(|image| image.detection),
        streak: measured.and_then(|image| image.streak),
        catalogue,
        filled_in: measured.is_some_and(|image| image.detection.is_none()),
    }
}

/// What the button can do for a group of `count` images. `busy` is the group whose analysis
/// runs.
fn analyse_state(count: usize, run: Option<&Run>, busy: Option<usize>) -> Press {
    match run {
        _ if images_used(count).is_none() || busy.is_some() => Press::Off,
        Some(Run::Done(..)) => Press::Again,
        _ => Press::Next,
    }
}

/// What the window says for the shown group, of `count` images. `busy` is the group whose
/// analysis runs.
fn status(count: usize, run: Option<&Run>, busy: Option<usize>) -> Vec<String> {
    let mut lines = match run {
        _ if count == 0 => return Vec::new(),
        Some(Run::Running { .. }) => return vec!["Analysing…".to_owned()],
        Some(Run::Done(analysis, ..)) => summary(analysis, count),
        Some(Run::Failed(why)) => vec![why.clone()],
        None if images_used(count).is_none() => vec!["Needs 3 images".to_owned()],
        None => Vec::new(),
    };
    // It says why the button is greyed.
    lines.extend(busy.map(|group| format!("Analysing group {}…", group + 1)));
    lines
}

/// What the window says about an analysis of a group of `count` images.
fn summary(analysis: &Analysis, count: usize) -> Vec<String> {
    let streaks = analysis.streaks();
    let mut lines = vec![match streaks {
        0 => "No streak found".to_owned(),
        found => format!("{found} streaks"),
    }];
    if streaks > 0 {
        for image in &analysis.images {
            let number = image.index + 1;
            match (&image.detection, &image.streak) {
                (None, Some(_)) => lines.push(format!("Image {number}: filled in, not detected")),
                (_, None) => lines.push(format!("Image {number}: nothing was measured")),
                (Some(_), Some(_)) => {}
            }
        }
    }
    if count > analysis.images.len() {
        let used: Vec<String> = analysis
            .images
            .iter()
            .map(|image| (image.index + 1).to_string())
            .collect();
        lines.push(format!("Used images {} of {count}", used.join(", ")));
    }
    lines
}

/// Loads the model in the background at start-up, so that the first analysis does not wait.
pub(super) fn load_model_early(model: Arc<Model>, cx: &mut Context<Tracker>) {
    cx.background_executor()
        .spawn(async move {
            if let Ok(settings) = load_settings() {
                // The first analysis loads again and says why it cannot.
                let _ = model.load(&settings.model);
            }
        })
        .detach();
}

/// The settings of the settings file, or the defaults.
pub(super) fn load_settings() -> Result<Settings, String> {
    Settings::load(Path::new(SETTINGS_FILE)).map_err(|cause| full_text(&cause))
}

/// The message of `error` and of each of its causes.
pub(super) fn full_text(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        text = format!("{text}: {next}");
        cause = next.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_session::{Detection, Streak};

    use super::*;

    /// A measured image at `index`, with a box or not and a streak or not.
    fn image(index: usize, found: bool, measured: bool) -> Measured {
        Measured {
            index,
            width: 100,
            height: 100,
            detection: found.then_some(Detection {
                left: 1.0,
                top: 1.0,
                right: 2.0,
                bottom: 2.0,
                confidence: 0.8,
            }),
            streak: measured.then_some(Streak {
                start: [1.0, 1.0],
                end: [2.0, 2.0],
                strength: 3.0,
            }),
            shot: None,
        }
    }

    #[test]
    fn an_image_that_was_not_used_still_shows_the_catalogue_position() {
        let ends = [[1.0, 2.0], [3.0, 4.0]];

        let marks = marks_of([640, 480], None, Some(ends));

        assert_eq!((marks.width, marks.height), (640, 480));
        assert_eq!(marks.catalogue, Some(ends));
        assert!(marks.detection.is_none() && marks.streak.is_none() && !marks.filled_in);
    }

    #[rstest]
    #[case::found(true, false)]
    #[case::filled_in(false, true)]
    fn a_used_image_shows_what_was_measured(#[case] found: bool, #[case] filled_in: bool) {
        let measured = image(0, found, true);

        let marks = marks_of([100, 100], Some(&measured), None);

        assert_eq!(marks.detection, measured.detection);
        assert_eq!(marks.streak, measured.streak);
        assert_eq!(marks.catalogue, None);
        assert_eq!(marks.filled_in, filled_in);
    }

    #[rstest]
    #[case::three(
        [(true, true), (true, true), (true, true)], 3,
        &["3 streaks"]
    )]
    #[case::filled_in(
        [(true, true), (false, true), (true, true)], 3,
        &["3 streaks", "Image 2: filled in, not detected"]
    )]
    #[case::nothing_there(
        [(true, true), (true, true), (false, false)], 3,
        &["2 streaks", "Image 3: nothing was measured"]
    )]
    #[case::a_box_with_no_line(
        [(true, false), (true, true), (true, true)], 3,
        &["2 streaks", "Image 1: nothing was measured"]
    )]
    #[case::no_streak(
        [(false, false), (false, false), (false, false)], 3,
        &["No streak found"]
    )]
    fn says_what_was_found(
        #[case] images: [(bool, bool); 3],
        #[case] count: usize,
        #[case] lines: &[&str],
    ) {
        let images = images
            .into_iter()
            .enumerate()
            .map(|(index, (found, measured))| image(index, found, measured))
            .collect();

        assert_eq!(summary(&Analysis { images }, count), lines);
    }

    /// A finished analysis, a failed one and one that runs, or none.
    fn run(kind: &str) -> Option<Run> {
        let images = [0, 1, 2].map(|index| image(index, true, true)).to_vec();
        match kind {
            "done" => Some(Run::Done(
                Analysis { images },
                Catalogue::Found(None),
                Vec::new(),
            )),
            "failed" => Some(Run::Failed("why".to_owned())),
            "running" => Some(Run::Running {
                _task: Task::ready(()),
            }),
            _ => None,
        }
    }

    #[rstest]
    #[case::no_group(0, "", None, &[])]
    #[case::a_group_to_analyse(3, "", None, &[])]
    #[case::too_small(2, "", None, &["Needs 3 images"])]
    #[case::running(3, "running", Some(1), &["Analysing…"])]
    #[case::done(3, "done", None, &["3 streaks"])]
    #[case::failed(3, "failed", None, &["why"])]
    #[case::another_runs(3, "", Some(1), &["Analysing group 2…"])]
    #[case::done_while_another_runs(3, "done", Some(1), &["3 streaks", "Analysing group 2…"])]
    #[case::failed_while_another_runs(3, "failed", Some(1), &["why", "Analysing group 2…"])]
    #[case::too_small_while_another_runs(
        2, "", Some(0),
        &["Needs 3 images", "Analysing group 1…"]
    )]
    fn says_what_the_shown_group_has(
        #[case] count: usize,
        #[case] kind: &str,
        #[case] busy: Option<usize>,
        #[case] lines: &[&str],
    ) {
        assert_eq!(status(count, run(kind).as_ref(), busy), lines);
    }

    #[test]
    fn a_large_group_says_which_images_were_used() {
        let images = [0, 2, 4].map(|index| image(index, true, true)).to_vec();

        assert_eq!(
            summary(&Analysis { images }, 5),
            ["3 streaks", "Used images 1, 3, 5 of 5"]
        );
    }

    /// An error with a name and, or not, a cause.
    #[derive(Debug)]
    struct Named(&'static str, Option<Box<Named>>);

    impl std::fmt::Display for Named {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }

    impl Error for Named {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            self.1
                .as_deref()
                .map(|cause| cause as &(dyn Error + 'static))
        }
    }

    #[test]
    fn an_error_is_told_with_all_of_its_causes() {
        let third = Named("third", None);
        let second = Named("second", Some(Box::new(third)));
        let first = Named("first", Some(Box::new(second)));

        assert_eq!(full_text(&first), "first: second: third");
    }

    #[rstest]
    #[case::ready(3, "", None, Press::Next)]
    #[case::try_again_after_a_failure(3, "failed", None, Press::Next)]
    #[case::done_already(3, "done", None, Press::Again)]
    #[case::no_group(0, "", None, Press::Off)]
    #[case::too_small(2, "", None, Press::Off)]
    #[case::running(3, "running", Some(1), Press::Off)]
    #[case::another_runs(3, "", Some(1), Press::Off)]
    #[case::done_while_another_runs(3, "done", Some(1), Press::Off)]
    fn the_button_stands_out_only_when_it_is_the_next_step(
        #[case] count: usize,
        #[case] kind: &str,
        #[case] busy: Option<usize>,
        #[case] look: Press,
    ) {
        assert_eq!(analyse_state(count, run(kind).as_ref(), busy), look);
    }
}
