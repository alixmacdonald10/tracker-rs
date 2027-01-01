//! The candidates of the shown group, and the download of the catalogue records.

use gpui::{Context, Div, Stateful, Task, div, prelude::*, px, relative, rgb};
use tracker_session::{Candidate, Day, Identification, Login, Search, Settings, download};

use super::{
    LINE, MUTED, Tracker,
    analysis::{Run, full_text, load_settings},
    button, disabled_button,
};

/// The most of the column that the panel takes, so that the picture keeps its space in a window
/// of any height. A longer list scrolls.
const MAX_SHARE: f32 = 0.3;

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
    pub(super) fn candidates_panel(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let panel = panel(self.shown_catalogue()?, &self.download)?;
        let press = panel.download.map(|(_, ready)| {
            let press = if ready {
                button("download", "Download catalogue", false)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download(cx)))
                    .into_any_element()
            } else {
                disabled_button("Download catalogue").into_any_element()
            };
            div().flex().pt_1().child(press)
        });
        Some(
            div()
                .id("candidates")
                .flex_none()
                .max_h(relative(MAX_SHARE))
                .overflow_y_scroll()
                .p_2()
                .border_t_1()
                .border_color(rgb(LINE))
                .child(div().text_color(rgb(MUTED)).child("CANDIDATES"))
                .children(panel.lines.into_iter().map(|line| div().child(line)))
                .children(panel.rows.into_iter().map(row))
                .children(press)
                .children(panel.failure.map(|why| div().child(why))),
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
        lines: Vec::new(),
        rows: Vec::new(),
        download: None,
        failure: None,
    };
    match catalogue {
        Catalogue::Searching { .. } => shown.lines.push("Searching the catalogue…".to_owned()),
        Catalogue::Found(None) => return None,
        Catalogue::Found(Some(Identification::NoCatalogue(day))) => {
            shown.lines.push(format!("No catalogue for {day}."));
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
    shown.lines.push(format!("Catalogue for {}.", search.day));
    shown.lines.push(match matched {
        Some(found) => format!("Match: {} (#{}).", found.name, found.number),
        None => "Unknown object.".to_owned(),
    });
    let fit = search
        .candidates
        .iter()
        .filter(|candidate| candidate.within(search.limits))
        .count();
    if fit > 1 {
        let several = format!("{fit} objects are within the limits. The match is the nearest.");
        shown.lines.push(several);
    }
    if search.candidates.is_empty() {
        let none = "Nothing in the catalogue is near the streaks.";
        shown.lines.push(none.to_owned());
    }
    shown.rows = search
        .candidates
        .iter()
        .enumerate()
        .map(|(at, candidate)| Row {
            matched: at == 0 && matched.is_some(),
            name: candidate.name.clone(),
            number: format!("#{}", candidate.number),
            position: format!("{:.1}′", candidate.position_arcmin),
            motion: if candidate.moves_as_seen(search.limits) {
                "motion ok"
            } else {
                "motion no"
            },
        })
        .collect();
}

fn row(row: Row) -> Div {
    div()
        .flex()
        .gap_2()
        .child(
            div()
                .flex_none()
                .w(px(10.0))
                .child(if row.matched { ">" } else { "" }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(row.name),
        )
        .child(div().flex_none().text_color(rgb(MUTED)).child(row.number))
        .child(
            div()
                .flex_none()
                .w(px(64.0))
                .text_right()
                .child(row.position),
        )
        .child(div().flex_none().w(px(72.0)).child(row.motion))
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
            number: format!("#{number}"),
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

        assert_eq!(
            shown.lines,
            ["Catalogue for 2030-01-02.", "Match: MADE UP 3 (#3)."]
        );
        assert_eq!(
            shown.rows,
            [
                row_of(true, 3, "0.5′", "motion ok"),
                row_of(false, 4, "5.2′", "motion no"),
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
                "Catalogue for 2030-01-02.",
                "Match: MADE UP 3 (#3).",
                "3 objects are within the limits. The match is the nearest."
            ]
        );
    }

    #[test]
    fn calls_the_object_unknown_when_the_nearest_is_outside_the_limits() {
        let shown = shown(&searched(vec![candidate(4, 0.5, 9.0)]));

        assert_eq!(
            shown.lines,
            ["Catalogue for 2030-01-02.", "Unknown object."]
        );
        assert_eq!(shown.rows, [row_of(false, 4, "0.5′", "motion no")]);
    }

    #[test]
    fn says_that_nothing_is_near() {
        let shown = shown(&searched(Vec::new()));

        assert_eq!(
            shown.lines,
            [
                "Catalogue for 2030-01-02.",
                "Unknown object.",
                "Nothing in the catalogue is near the streaks."
            ]
        );
    }

    #[test]
    fn offers_to_download_records_that_are_missing() {
        let shown = shown(&missing());

        assert_eq!(shown.lines, ["No catalogue for 2030-01-02."]);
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
}
