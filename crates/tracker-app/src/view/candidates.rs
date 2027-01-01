//! The candidates of the shown group, and the download of the catalogue records.

use gpui::{Context, Div, Stateful, Task, Window, div, prelude::*, px, relative, rgb};
use tracker_session::{Candidate, Day, Identification, Login, Search, Settings, download};

use super::{
    Tracker,
    analysis::{Run, full_text, load_settings},
    theme::{LINE, MUTED, Mark, SECONDARY, SWATCH_WIDTH, button, disabled_button, swatch},
};

/// The most of the column that the panel takes, so that the picture keeps its space in a window
/// of any height. Only a long message reaches it, and then the panel scrolls.
const MAX_SHARE: f32 = 0.45;
/// A window lower than this shows fewer rows, so that the picture keeps its room.
const LOW_WINDOW: f32 = 700.0;
const ROW_HEIGHT: f32 = 24.0;
const NUMBER_WIDTH: f32 = 52.0;
const OFFSET_WIDTH: f32 = 48.0;
const MOTION_WIDTH: f32 = 52.0;
/// A wider table puts the figures too far from their names.
const TABLE_MAX_WIDTH: f32 = 560.0;

/// What the catalogue says about the streaks of an analysis.
pub(super) enum Catalogue {
    /// The records are being searched. Dropping the task drops the result.
    Searching { _task: Task<()> },
    /// `None` when there is no streak to compare.
    Found(Option<Identification>),
}

// TODO: add a panel of downloads, with a progress bar or a spinner for each. A download shows
// only as a line of text and a greyed button now.
/// The download of the records of one day. One runs at a time, and it goes on when another
/// folder is opened.
#[derive(Default)]
pub(super) struct Download {
    running: Option<Day>,
    /// The day of the last download that failed, and why.
    failed: Option<(Day, String)>,
}

/// What the panel shows.
#[derive(Debug, PartialEq)]
struct Panel {
    /// The answer: the name of the match, or that there is none.
    headline: Option<String>,
    lines: Vec<String>,
    rows: Vec<Row>,
    /// The day that the button downloads, and whether it can be pressed now.
    download: Option<(Day, bool)>,
    /// Why the last download of that day failed. It goes under the button, which it must not
    /// push out of sight.
    failure: Option<String>,
}

/// One candidate.
#[derive(Debug, PartialEq)]
struct Row {
    matched: bool,
    name: String,
    number: String,
    position: String,
    motion: &'static str,
}

impl Tracker {
    fn shown_catalogue(&self) -> Option<&Catalogue> {
        match self.analyses.get(&self.shown.group) {
            Some(Run::Done(_, catalogue, _)) => Some(catalogue),
            _ => None,
        }
    }

    pub(super) fn shown_search(&self) -> Option<&Search> {
        match self.shown_catalogue()? {
            Catalogue::Found(Some(Identification::Searched(search))) => Some(search),
            _ => None,
        }
    }

    /// The catalogue object that the streaks of the shown group are of, when one is found.
    pub(super) fn shown_match(&self) -> Option<&Candidate> {
        self.shown_search()?.matched()
    }

    /// Downloads the records that the shown group is missing, unless a download runs.
    pub(super) fn start_download(&mut self, cx: &mut Context<Self>) {
        let wanted = self
            .shown_catalogue()
            .and_then(|catalogue| panel(catalogue, &self.download)?.download);
        let Some((day, true)) = wanted else {
            return;
        };
        let made = cx.background_executor().spawn(async move { fetch(day) });
        self.download = Download {
            running: Some(day),
            failed: None,
        };
        cx.spawn(async move |this, cx| {
            let made = made.await;
            // An error here means that the window is closed, so there is nothing to show.
            let _ = this.update(cx, |this, cx| {
                this.download.running = None;
                match made {
                    Ok(settings) => this.search_again(day, &settings, cx),
                    Err(why) => {
                        // The window's text cannot be copied, and this can. It holds no login.
                        eprintln!("download failed: {why}");
                        this.download.failed = Some((day, why));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Searches the records for each analysis that was waiting for those of `day`.
    fn search_again(&mut self, day: Day, settings: &Settings, cx: &mut Context<Self>) {
        for (&group, run) in &mut self.analyses {
            let Run::Done(analysis, catalogue, _) = run else {
                continue;
            };
            if !waits_for(catalogue, day) {
                continue;
            }
            let (analysis, settings) = (analysis.clone(), settings.clone());
            let made = cx
                .background_executor()
                .spawn(async move { tracker_session::identify(&analysis, &settings) });
            let task = cx.spawn(async move |this, cx| {
                let made = made.await;
                // An error here means that the window is closed, so there is nothing to show.
                let _ = this.update(cx, |this, cx| {
                    if let Some(Run::Done(_, catalogue, _)) = this.analyses.get_mut(&group) {
                        *catalogue = Catalogue::Found(made);
                    }
                    cx.notify();
                });
            });
            *catalogue = Catalogue::Searching { _task: task };
        }
    }

    /// The panel under the picture, when the shown group has something to say about the
    /// catalogue.
    pub(super) fn candidates_panel(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let panel = panel(self.shown_catalogue()?, &self.download)?;
        let press = panel.download.map(|(_, ready)| {
            let press = if ready {
                button("download", "Download catalogue", "D", true)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download(cx)))
                    .into_any_element()
            } else {
                disabled_button("Download catalogue", "D").into_any_element()
            };
            div().flex().pt_2().child(press)
        });
        let height = list_height(window.viewport_size().height.into());
        let name = name_column(panel.rows.len(), height);
        let table = (!panel.rows.is_empty()).then(|| {
            let names = columns(
                div(),
                div().child(name),
                ["Number", "Offset", "Motion"].map(str::to_owned),
            );
            let list = div()
                .id(("rows", self.shown.group))
                .max_h(px(height))
                .overflow_y_scroll()
                .children(panel.rows.into_iter().map(row));
            div()
                .flex()
                .flex_col()
                .max_w(px(TABLE_MAX_WIDTH))
                .pt_1()
                .child(names.text_xs().text_color(rgb(MUTED)))
                .child(list)
        });
        let mut lines = panel
            .lines
            .into_iter()
            .map(|line| div().text_xs().text_color(rgb(SECONDARY)).child(line));
        // The first line says where the answer is from. It goes beside it where there is room.
        let answer = panel.headline.map(|words| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_x_4()
                .max_w(px(TABLE_MAX_WIDTH))
                .child(div().text_lg().child(words))
                .children(lines.next())
        });
        Some(
            div()
                .id(("candidates", self.shown.group))
                .flex_none()
                .max_h(relative(MAX_SHARE))
                .overflow_y_scroll()
                .px_3()
                .py_2()
                .border_t_1()
                .border_color(rgb(LINE))
                .children(answer)
                .children(lines)
                .children(table)
                .children(press)
                .children(panel.failure.map(|why| div().pt_2().child(why))),
        )
    }
}

/// Downloads the records of `day` and gives the settings that say where they are.
fn fetch(day: Day) -> Result<Settings, String> {
    let settings = load_settings()?;
    let login = Login::from_variables(|name| std::env::var(name).ok())
        .map_err(|cause| full_text(&cause))?;
    download(&login, day, &settings.catalogue).map_err(|cause| full_text(&cause))?;
    Ok(settings)
}

/// Whether `catalogue` could not be searched for want of the records of `day`.
fn waits_for(catalogue: &Catalogue, day: Day) -> bool {
    matches!(
        catalogue,
        Catalogue::Found(Some(
            Identification::NoCatalogue(wanted) | Identification::BadCatalogue(wanted, _)
        )) if *wanted == day
    )
}

/// What the panel shows, or `None` when it has nothing to say.
fn panel(catalogue: &Catalogue, download: &Download) -> Option<Panel> {
    let mut shown = Panel {
        headline: None,
        lines: Vec::new(),
        rows: Vec::new(),
        download: None,
        failure: None,
    };
    match catalogue {
        Catalogue::Searching { .. } => shown.lines.push("Searching the catalogue…".to_owned()),
        Catalogue::Found(None) => return None,
        Catalogue::Found(Some(Identification::NoCatalogue(day))) => {
            shown.lines.push(format!("No catalogue for {day}"));
            offer(&mut shown, *day, download);
        }
        Catalogue::Found(Some(Identification::BadCatalogue(day, error))) => {
            shown.lines.push(full_text(error));
            offer(&mut shown, *day, download);
        }
        Catalogue::Found(Some(Identification::Searched(search))) => list(&mut shown, search),
    }
    Some(shown)
}

/// Adds the button that downloads the records of `day`, and how the download goes.
fn offer(shown: &mut Panel, day: Day, download: &Download) {
    if let Some(running) = download.running {
        // It also says why the button is greyed.
        shown
            .lines
            .push(format!("Downloading the catalogue for {running}…"));
    }
    if let Some((_, why)) = download
        .failed
        .as_ref()
        .filter(|(failed, _)| *failed == day)
    {
        shown.failure = Some(why.clone());
    }
    shown.download = Some((day, download.running.is_none()));
}

/// Adds what the records say about the streaks.
fn list(shown: &mut Panel, search: &Search) {
    let matched = search.matched();
    let (headline, how) = match matched {
        Some(found) => (found.name.clone(), "Match"),
        None => ("Unknown object".to_owned(), "No match"),
    };
    shown.headline = Some(headline);
    shown
        .lines
        .push(format!("{how} in the catalogue of {}", search.day));
    let fit = search
        .candidates
        .iter()
        .filter(|candidate| candidate.within(search.limits))
        .count();
    if fit > 1 {
        let several = format!("{fit} objects are within the limits, so the match is the nearest");
        shown.lines.push(several);
    }
    if search.candidates.is_empty() {
        let none = "Nothing in the catalogue is near the streaks";
        shown.lines.push(none.to_owned());
    }
    shown.rows = search
        .candidates
        .iter()
        .enumerate()
        .map(|(at, candidate)| Row {
            matched: at == 0 && matched.is_some(),
            name: candidate.name.clone(),
            number: candidate.number.to_string(),
            position: format!("{:.1}′", candidate.position_arcmin),
            motion: if candidate.moves_as_seen(search.limits) {
                "agrees"
            } else {
                "differs"
            },
        })
        .collect();
}

/// The height of the list of candidates in a window of height `window`: whole rows, so that no
/// row shows cut in half. Five is as many as the search lists, unless more fit its limits.
fn list_height(window: f32) -> f32 {
    let rows = if window < LOW_WINDOW { 2.0 } else { 5.0 };
    rows * ROW_HEIGHT
}

/// The name over the first column. The list draws no scrollbar, so it says when `count` rows do
/// not fit in `height`.
fn name_column(count: usize, height: f32) -> String {
    #[allow(clippy::cast_precision_loss)] // A short list.
    let cut = count as f32 * ROW_HEIGHT > height;
    if cut {
        format!("{count} candidates, scroll")
    } else {
        "Candidate".to_owned()
    }
}

/// One line of the table of candidates: a mark, a name, and three narrow columns.
fn columns(mark: Div, name: Div, [number, offset, motion]: [String; 3]) -> Div {
    let narrow = |width: f32| div().flex_none().w(px(width));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .h(px(ROW_HEIGHT))
        .child(div().flex().flex_none().w(px(SWATCH_WIDTH)).child(mark))
        .child(
            name.flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .child(narrow(NUMBER_WIDTH).text_right().child(number))
        .child(narrow(OFFSET_WIDTH).text_right().child(offset))
        .child(narrow(MOTION_WIDTH).child(motion))
}

/// A candidate. The match has the ring that marks its place on the picture.
fn row(row: Row) -> Div {
    let mark = if row.matched {
        swatch(Mark::Place, true)
    } else {
        div()
    };
    columns(
        mark,
        div().child(row.name),
        [row.number, row.position, row.motion.to_owned()],
    )
}

#[cfg(test)]
mod tests {
    use rstest::rstest;
    use tracker_session::{CatalogueError, Instant, Limits};

    use super::*;

    fn day(date: i32) -> Day {
        Day::of(Instant::from_datetime(2030, 1, date, 12, 0, 0.0).unwrap())
    }

    fn candidate(number: i32, position_arcmin: f64, motion_percent: f64) -> Candidate {
        let epoch = Instant::from_datetime(2030, 1, 2, 0, 0, 0.0).unwrap();
        let text = crate::made_up_elements::three_lines(number, epoch, 1.0, 0.0);
        let object = tracker_catalogue::read(&text).remove(0);
        Candidate {
            number: object.number,
            designator: object.designator,
            name: object.name,
            position_arcmin,
            motion_percent,
            orbit: object.orbits[0].clone(),
        }
    }

    fn searched(candidates: Vec<Candidate>) -> Catalogue {
        Catalogue::Found(Some(Identification::Searched(Search {
            day: day(2),
            limits: Limits {
                position_arcmin: 5.0,
                motion_percent: 5.0,
            },
            eccentricity: 0.01,
            candidates,
        })))
    }

    fn missing() -> Catalogue {
        Catalogue::Found(Some(Identification::NoCatalogue(day(2))))
    }

    fn bad() -> Catalogue {
        let error = CatalogueError::BadReply;
        Catalogue::Found(Some(Identification::BadCatalogue(day(2), error)))
    }

    fn row_of(matched: bool, number: i32, position: &str, motion: &'static str) -> Row {
        Row {
            matched,
            name: format!("MADE UP {number}"),
            number: number.to_string(),
            position: position.to_owned(),
            motion,
        }
    }

    fn shown(catalogue: &Catalogue) -> Panel {
        panel(catalogue, &Download::default()).unwrap()
    }

    #[test]
    fn shows_nothing_without_a_streak() {
        assert_eq!(panel(&Catalogue::Found(None), &Download::default()), None);
    }

    #[test]
    fn says_that_it_is_searching() {
        let shown = shown(&Catalogue::Searching {
            _task: Task::ready(()),
        });

        assert_eq!(shown.lines, ["Searching the catalogue…"]);
        assert_eq!(shown.download, None);
    }

    #[test]
    fn lists_the_candidates_and_marks_the_match() {
        let shown = shown(&searched(vec![
            candidate(3, 0.5, 1.0),
            candidate(4, 5.2, 9.0),
        ]));

        assert_eq!(shown.headline.as_deref(), Some("MADE UP 3"));
        assert_eq!(shown.lines, ["Match in the catalogue of 2030-01-02"]);
        assert_eq!(
            shown.rows,
            [
                row_of(true, 3, "0.5′", "agrees"),
                row_of(false, 4, "5.2′", "differs"),
            ]
        );
        assert_eq!(shown.download, None);
    }

    #[test]
    fn says_when_more_than_one_object_fits() {
        // The list can be longer than the panel, so the line says how many there are.
        let shown = shown(&searched(vec![
            candidate(3, 0.5, 1.0),
            candidate(4, 0.6, 1.0),
            candidate(5, 0.7, 1.0),
            candidate(6, 9.0, 1.0),
        ]));

        assert_eq!(
            shown.lines,
            [
                "Match in the catalogue of 2030-01-02",
                "3 objects are within the limits, so the match is the nearest"
            ]
        );
    }

    #[test]
    fn calls_the_object_unknown_when_the_nearest_is_outside_the_limits() {
        let shown = shown(&searched(vec![candidate(4, 0.5, 9.0)]));

        assert_eq!(shown.headline.as_deref(), Some("Unknown object"));
        assert_eq!(shown.lines, ["No match in the catalogue of 2030-01-02"]);
        assert_eq!(shown.rows, [row_of(false, 4, "0.5′", "differs")]);
    }

    #[test]
    fn says_that_nothing_is_near() {
        let shown = shown(&searched(Vec::new()));

        assert_eq!(
            shown.lines,
            [
                "No match in the catalogue of 2030-01-02",
                "Nothing in the catalogue is near the streaks"
            ]
        );
    }

    #[test]
    fn offers_to_download_records_that_are_missing() {
        let shown = shown(&missing());

        assert_eq!(shown.headline, None);
        assert_eq!(shown.lines, ["No catalogue for 2030-01-02"]);
        assert_eq!(shown.download, Some((day(2), true)));
        assert_eq!(shown.rows, []);
    }

    #[test]
    fn offers_to_download_records_again_when_they_cannot_be_used() {
        let shown = shown(&bad());

        assert_eq!(shown.lines, [full_text(&CatalogueError::BadReply)]);
        assert_eq!(shown.download, Some((day(2), true)));
    }

    #[rstest]
    #[case::of_this_day(Some(2), None, &["Downloading the catalogue for 2030-01-02…"], None, false)]
    #[case::of_another_day(Some(3), None, &["Downloading the catalogue for 2030-01-03…"], None, false)]
    #[case::failed_for_this_day(None, Some(2), &[], Some("why"), true)]
    #[case::failed_for_another_day(None, Some(3), &[], None, true)]
    fn says_how_the_download_goes(
        #[case] running: Option<i32>,
        #[case] failed: Option<i32>,
        #[case] said: &[&str],
        #[case] failure: Option<&str>,
        #[case] ready: bool,
    ) {
        let download = Download {
            running: running.map(day),
            failed: failed.map(|date| (day(date), "why".to_owned())),
        };

        let shown = panel(&missing(), &download).unwrap();

        assert_eq!(shown.lines[1..], *said);
        assert_eq!(shown.download, Some((day(2), ready)));
        assert_eq!(shown.failure.as_deref(), failure);
    }

    #[rstest]
    #[case::missing(missing(), 2, true)]
    #[case::missing_another_day(missing(), 3, false)]
    #[case::bad(bad(), 2, true)]
    #[case::bad_another_day(bad(), 3, false)]
    #[case::searched(searched(Vec::new()), 2, false)]
    #[case::no_streak(Catalogue::Found(None), 2, false)]
    fn searches_again_only_where_the_records_were_wanted(
        #[case] catalogue: Catalogue,
        #[case] date: i32,
        #[case] again: bool,
    ) {
        assert_eq!(waits_for(&catalogue, day(date)), again);
    }

    #[rstest]
    #[case::default_window(800.0, 5.0)]
    #[case::just_high_enough(700.0, 5.0)]
    #[case::just_too_low(699.0, 2.0)]
    #[case::small_window(600.0, 2.0)]
    #[case::large_window(1600.0, 5.0)]
    fn the_list_is_a_whole_number_of_rows_high(#[case] window: f32, #[case] rows: f32) {
        assert!((list_height(window) - rows * ROW_HEIGHT).abs() < 0.01);
    }

    #[rstest]
    #[case::all_in_view(5, 800.0, "Candidate")]
    #[case::one_too_many(6, 800.0, "6 candidates, scroll")]
    #[case::low_window_all_in_view(2, 600.0, "Candidate")]
    #[case::low_window_cut(3, 600.0, "3 candidates, scroll")]
    fn the_list_says_when_rows_are_out_of_view(
        #[case] count: usize,
        #[case] window: f32,
        #[case] name: &str,
    ) {
        assert_eq!(name_column(count, list_height(window)), name);
    }
}
