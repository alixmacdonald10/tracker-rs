//! The window: the groups of the open folder, the images of one group, and the globe.

mod analysis;
mod candidates;
mod orbit;
mod sky;
mod theme;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use gpui::{
    AnyElement, Context, Div, FocusHandle, ObjectFit, PathPromptOptions, RenderImage, ScrollHandle,
    SharedString, Stateful, Task, Window, actions, div, img, prelude::*, px, rgb,
};
use image::Frame;
use tracker_session::{
    Folder, Group, Image, ImageError, ImageFile, Model, Shot, Unread, Unreadable, open_folder,
};

use self::{
    analysis::{Run, full_text, load_model_early},
    candidates::Download,
    sky::Sky,
    theme::{
        BACKGROUND, CONTROL_HEIGHT, LINE, MUTED, PANEL, SECONDARY, TEXT, button, heading,
        selectable, tab, tabular_figures,
    },
};
use crate::{picture::picture, timeline::image_label};

actions!(
    tracker,
    [
        OpenFolder,
        Quit,
        PreviousGroup,
        NextGroup,
        PreviousImage,
        NextImage,
        PlayPause,
        StepBack,
        StepForward,
        ImageTime,
        TurnLeft,
        TurnRight,
        TurnUp,
        TurnDown,
        ZoomIn,
        ZoomOut,
        Analyse,
        ToggleBox,
        ToggleStreak,
        ToggleCatalogue,
        DownloadCatalogue,
        ToggleGlobe
    ]
);

/// What the window says when a header has no plate solution.
const NO_SKY: &str = "no sky coordinates in the header (plate-solve the image first)";
/// What the window says when a header gives its sky coordinates in no form that is read.
const NO_MATRIX: &str = "the header has no CD matrix, the only form of plate solution that is read";
/// The width of the list of groups.
const SIDEBAR_WIDTH: f32 = 180.0;
/// Three whole rows of image tabs, with the gaps between them. More rows scroll, so that the
/// picture keeps its space.
const TABS_MAX_HEIGHT: f32 = 92.0;
/// The least width for the name of the file under the picture.
const FILE_NAME_WIDTH: f32 = 160.0;

enum State {
    Empty,
    Reading,
    Open(PathBuf, Folder),
    Failed(String),
}

enum Picture {
    /// Dropping the task drops the result. Work that has started still runs to its end.
    Loading {
        _task: Task<()>,
    },
    Ready {
        picture: Arc<RenderImage>,
        /// The columns and rows of the image.
        size: [usize; 2],
        /// Where and when it was taken, for the marks that come from an orbit.
        shot: Box<Shot>,
    },
    Failed(String),
}

/// The group and the image on screen, both counted from 0.
#[derive(Clone, Copy, Default)]
struct Shown {
    group: usize,
    image: usize,
}

pub struct Tracker {
    focus: FocusHandle,
    state: State,
    shown: Shown,
    /// The pictures of the shown group, each made when it is first shown.
    pictures: HashMap<usize, Picture>,
    /// Keeps the shown group in sight in a long list.
    group_list: ScrollHandle,
    /// Keeps the shown tab in sight in a large group.
    tab_list: ScrollHandle,
    /// The folder read in progress. A new one replaces it, and the old result is dropped.
    reading: Task<()>,
    /// The globe and the time.
    sky: Sky,
    /// The analysis of each group of the open folder that was asked for.
    analyses: HashMap<usize, Run>,
    model: Arc<Model>,
    show_boxes: bool,
    show_streaks: bool,
    show_catalogue: bool,
    download: Download,
}

impl Tracker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let model = Arc::new(Model::default());
        load_model_early(Arc::clone(&model), cx);
        Self {
            focus,
            state: State::Empty,
            shown: Shown::default(),
            pictures: HashMap::new(),
            group_list: ScrollHandle::new(),
            tab_list: ScrollHandle::new(),
            reading: Task::ready(()),
            sky: Sky::default(),
            analyses: HashMap::new(),
            model,
            show_boxes: true,
            show_streaks: true,
            show_catalogue: true,
            download: Download::default(),
        }
    }

    /// Reads the images in `path` and shows the first one.
    pub fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.drop_pictures(window, cx);
        self.reset_time();
        self.analyses.clear();
        self.state = State::Reading;
        self.shown = Shown::default();
        self.group_list.scroll_to_item(0);
        self.tab_list.scroll_to_item(0);
        let read = cx.background_executor().spawn({
            let path = path.clone();
            async move { open_folder(&path) }
        });
        self.reading = cx.spawn(async move |this, cx| {
            let read = read.await;
            // An error here means that the window is closed, so there is nothing to show.
            let _ = this.update(cx, |this, cx| {
                this.state = match read {
                    Ok(folder) => State::Open(path, folder),
                    Err(error) => State::Failed(full_text(&error)),
                };
                this.load_shown(cx);
                cx.notify();
            });
        });
        cx.notify();
    }

    fn choose_folder(window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = chosen.await;
            // An error here means that the window is closed, so there is nothing to show.
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        this.open(path, window, cx);
                    }
                }
                // The user closed the dialog.
                Ok(Ok(None)) | Err(_) => {}
                Ok(Err(cause)) => {
                    this.drop_pictures(window, cx);
                    this.reset_time();
                    this.analyses.clear();
                    this.state = State::Failed(format!("cannot show the folder dialog: {cause}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn groups(&self) -> &[Group] {
        match &self.state {
            State::Open(_, folder) => &folder.groups,
            _ => &[],
        }
    }

    fn shown_group(&self) -> &[ImageFile] {
        self.groups()
            .get(self.shown.group)
            .map_or(&[], Vec::as_slice)
    }

    fn show(&mut self, shown: Shown, window: &mut Window, cx: &mut Context<Self>) {
        if shown.group != self.shown.group {
            self.drop_pictures(window, cx);
            self.reset_time();
            self.group_list.scroll_to_item(shown.group);
        }
        self.shown = shown;
        self.reveal_globe();
        self.tab_list.scroll_to_item(shown.image);
        self.load_shown(cx);
        cx.notify();
    }

    fn step_group(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let group = step(self.shown.group, by, self.groups().len());
        if group != self.shown.group {
            self.show(Shown { group, image: 0 }, window, cx);
        }
    }

    fn step_image(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let image = step(self.shown.image, by, self.shown_group().len());
        let group = self.shown.group;
        self.show(Shown { group, image }, window, cx);
    }

    /// GPUI keeps each picture in video memory until it is told to drop it.
    fn drop_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (_, shown) in self.pictures.drain() {
            if let Picture::Ready { picture, .. } = shown {
                cx.drop_image(picture, Some(window));
            }
        }
    }

    // TODO: load all the images of a group when you choose the group, so that you can move
    // between them with no wait. Load the shown image first, and limit how many the app holds: a
    // large group of large images can need gigabytes of memory.
    /// Makes the picture of the shown image, unless it is made or on its way.
    fn load_shown(&mut self, cx: &mut Context<Self>) {
        let index = self.shown.image;
        let Some(file) = self.shown_group().get(index) else {
            return;
        };
        if self.pictures.contains_key(&index) {
            return;
        }
        let path = file.path.clone();
        let made = cx.background_executor().spawn(async move {
            Image::open(&path).map(|image| {
                let picture = picture(image.width, image.height, &image.pixels);
                Picture::Ready {
                    picture: Arc::new(RenderImage::new(vec![Frame::new(picture)])),
                    size: [image.width, image.height],
                    shot: Box::new(Shot::of(&image)),
                }
            })
        });
        let task = cx.spawn(async move |this, cx| {
            let made = made.await;
            // An error here means that the window is closed, so there is nothing to show.
            let _ = this.update(cx, |this, cx| {
                let picture = made.unwrap_or_else(|cause| Picture::Failed(reason(&cause)));
                this.pictures.insert(index, picture);
                cx.notify();
            });
        });
        self.pictures
            .insert(index, Picture::Loading { _task: task });
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        let folder = match &self.state {
            State::Open(path, _) => path.display().to_string(),
            _ => String::new(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .h(px(48.0))
            .px_3()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(LINE))
            .child("Tracker")
            .child(
                button("open", "Open folder", "⌘O", false)
                    .on_click(cx.listener(|_, _, window, cx| Self::choose_folder(window, cx))),
            )
            .child(path_text(folder).flex_1().text_xs().text_color(rgb(MUTED)))
            .children(self.globe_button(cx))
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.groups().iter().enumerate().map(|(index, group)| {
            let count = group.len();
            let plural = if count == 1 { "" } else { "s" };
            let selected = index == self.shown.group;
            let row = div()
                .id(("group", index))
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(px(32.0))
                .px_2()
                .rounded_md();
            selectable(row, selected)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let shown = Shown {
                        group: index,
                        image: 0,
                    };
                    this.show(shown, window, cx);
                }))
                .child(format!("Group {}", index + 1))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(if selected { SECONDARY } else { MUTED }))
                        .child(format!("{count} image{plural}")),
                )
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR_WIDTH))
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(LINE))
            .child(heading("Groups"))
            .child(
                div()
                    .id("groups")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(2.0))
                    .px_1()
                    .overflow_y_scroll()
                    .track_scroll(&self.group_list)
                    .children(rows),
            )
            .child(self.analyse_panel(cx))
    }

    fn image_panel(&self, root: &Path, cx: &mut Context<Self>) -> Div {
        let tabs = (0..self.shown_group().len()).map(|index| {
            tab(
                ("image", index),
                (index + 1).to_string(),
                index == self.shown.image,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                let group = this.shown.group;
                let shown = Shown {
                    group,
                    image: index,
                };
                this.show(shown, window, cx);
            }))
        });
        let picture: AnyElement = match self.pictures.get(&self.shown.image) {
            // Out of the layout, so that the shape of the image cannot make the panel taller.
            Some(Picture::Ready { picture, .. }) => img(picture.clone())
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            Some(Picture::Failed(why)) => message(why.clone()),
            _ => message("Reading the image…"),
        };
        let file = self.shown_group().get(self.shown.image);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(CONTROL_HEIGHT))
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child("Image"),
                    )
                    .child(
                        div()
                            .id("tabs")
                            .flex()
                            .flex_wrap()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .max_h(px(TABS_MAX_HEIGHT))
                            .overflow_y_scroll()
                            .track_scroll(&self.tab_list)
                            .children(tabs),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .mx_3()
                    .child(picture)
                    .children(self.marks()),
            )
            .child(self.switches(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    // In a narrow window the file name goes on its own line.
                    .flex_wrap()
                    .gap_x_4()
                    .px_3()
                    .pb_2()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .children(file.map(|file| div().flex_none().child(image_label(file.start))))
                    .children(file.map(|file| {
                        div()
                            .flex_none()
                            .child(format!("{} s exposure", file.exposure_s))
                    }))
                    .children(self.not_used().then(|| {
                        div()
                            .flex_none()
                            .text_color(rgb(SECONDARY))
                            .child("Not used in the analysis")
                    }))
                    .children(file.map(|file| {
                        path_text(name_in(root, &file.path))
                            .flex_1()
                            .min_w(px(FILE_NAME_WIDTH))
                    })),
            )
    }

    fn main_panel(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let panel = div().flex().flex_col().flex_1().min_w_0();
        let (root, folder) = match &self.state {
            State::Empty => return panel.child(invitation("Open a folder of FITS images", cx)),
            State::Reading => return panel.child(message("Reading the folder…")),
            State::Failed(why) => return panel.child(invitation(why.clone(), cx)),
            State::Open(root, folder) => (root, folder),
        };
        let images = if !folder.groups.is_empty() {
            self.image_panel(root, cx)
        } else if folder.unreadable.is_empty() {
            div().flex_1().child(invitation(
                "No .fit, .fits or .fts files in this folder",
                cx,
            ))
        } else {
            div()
                .flex_1()
                .child(invitation("No image could be read", cx))
        };
        panel
            .child(images)
            .children(self.candidates_panel(window, cx))
            .when(!folder.unreadable.is_empty(), |panel| {
                panel.child(not_read(root, &folder.unreadable))
            })
    }
}

impl Render for Tracker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sky_actions(div(), cx)
            .key_context("Tracker")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &OpenFolder, window, cx| {
                Self::choose_folder(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Analyse, _, cx| this.start_analysis(cx)))
            .on_action(cx.listener(Self::toggle_box))
            .on_action(cx.listener(Self::toggle_streak))
            .on_action(cx.listener(Self::toggle_catalogue))
            .on_action(cx.listener(|this, _: &DownloadCatalogue, _, cx| this.start_download(cx)))
            .on_action(cx.listener(|this, _: &PreviousGroup, window, cx| {
                this.step_group(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextGroup, window, cx| {
                this.step_group(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PreviousImage, window, cx| {
                this.step_image(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &NextImage, window, cx| {
                this.step_image(1, window, cx);
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .text_sm()
            .font_features(tabular_figures())
            .child(self.toolbar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.sidebar(cx))
                    .child(self.main_panel(window, cx))
                    .children(self.globe_drawer(window, cx)),
            )
            .children(self.time_bar(cx))
    }
}

/// A line of text in the middle of the space it is given.
fn message(text: impl Into<SharedString>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p_4()
        .text_color(rgb(MUTED))
        .child(text.into())
        .into_any_element()
}

/// What there is to say when no folder is open, with the button that opens one.
fn invitation(text: impl Into<SharedString>, cx: &mut Context<Tracker>) -> Div {
    let press = button("open-here", "Open folder", "⌘O", true)
        .on_click(cx.listener(|_, _, window, cx| Tracker::choose_folder(window, cx)));
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .p_4()
        .text_center()
        .child(text.into())
        .child(press)
}

/// The files and folders that are not read, each with the reason.
fn not_read(root: &Path, unreadable: &[Unreadable]) -> Stateful<Div> {
    let rows = unreadable.iter().map(|file| {
        let name = name_in(root, &file.path);
        let why = match &file.cause {
            Unread::Image(cause) => reason(cause),
            Unread::LinkedFolder => file.cause.to_string(),
        };
        div().child(format!("{name}: {why}"))
    });
    div()
        .id("not-read")
        .flex_none()
        .max_h(px(120.0))
        .overflow_y_scroll()
        .px_3()
        .py_2()
        .bg(rgb(PANEL))
        .border_t_1()
        .border_color(rgb(LINE))
        .child(
            div()
                .text_xs()
                .text_color(rgb(MUTED))
                .child(format!("Not read: {}", unreadable.len())),
        )
        .children(rows)
}

/// A path on one line. A long one is cut at the start, because its end names the thing.
fn path_text(path: String) -> Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis_start()
        .child(path)
}

/// The path of a file as the window shows it: from the open folder.
fn name_in(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .display()
        .to_string()
}

/// What the window says about a file that cannot be read.
fn reason(cause: &ImageError) -> String {
    match cause {
        // A plate solution writes these cards.
        ImageError::MissingKeyword(key)
            if ["CTYPE", "CRVAL", "CRPIX"]
                .iter()
                .any(|card| key.starts_with(card)) =>
        {
            NO_SKY.to_owned()
        }
        ImageError::MissingKeyword("CD1_1") => NO_MATRIX.to_owned(),
        ImageError::Open(why) => format!("cannot open it: {why}"),
        other => other.to_string(),
    }
}

/// The index that is `by` places from `index`, in a list of `count`. It stops at both ends.
fn step(index: usize, by: isize, count: usize) -> usize {
    index.saturating_add_signed(by).min(count.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::forward(1, 1, 3, 2)]
    #[case::back(1, -1, 3, 0)]
    #[case::stops_at_the_end(2, 1, 3, 2)]
    #[case::stops_at_the_start(0, -1, 3, 0)]
    #[case::nothing_to_step_through(0, 1, 0, 0)]
    fn steps(#[case] index: usize, #[case] by: isize, #[case] count: usize, #[case] to: usize) {
        assert_eq!(step(index, by, count), to);
    }

    #[rstest]
    #[case("CTYPE1")]
    #[case("CTYPE2")]
    #[case("CRVAL1")]
    #[case("CRPIX2")]
    fn a_missing_sky_card_means_no_plate_solution(#[case] key: &'static str) {
        assert_eq!(reason(&ImageError::MissingKeyword(key)), NO_SKY);
    }

    #[test]
    fn a_header_without_a_matrix_is_not_called_unsolved() {
        // It can hold `CDELT` and `CROTA2` cards, which are a plate solution too.
        assert_eq!(reason(&ImageError::MissingKeyword("CD1_1")), NO_MATRIX);
    }

    #[rstest]
    #[case::another_card(ImageError::MissingKeyword("EXPTIME"))]
    #[case::a_bad_sky_card(ImageError::BadKeyword("CRVAL2"))]
    fn other_errors_keep_their_own_words(#[case] cause: ImageError) {
        assert_eq!(reason(&cause), cause.to_string());
    }

    #[rstest]
    #[case::in_the_folder("/data/a.fit", "a.fit")]
    #[case::in_a_subfolder("/data/night-1/a.fit", "night-1/a.fit")]
    #[case::outside_the_folder("/elsewhere/a.fit", "/elsewhere/a.fit")]
    fn names_a_file_from_the_open_folder(#[case] path: &str, #[case] name: &str) {
        assert_eq!(name_in(Path::new("/data"), Path::new(path)), name);
    }

    #[test]
    fn a_file_that_cannot_be_opened_says_why() {
        let cause = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        let why = cause.to_string();

        assert!(reason(&ImageError::Open(cause)).contains(&why));
    }
}
