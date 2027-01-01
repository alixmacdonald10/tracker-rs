//! The time that the globe shows, as seconds from the start of the shown group.

use std::time::Duration;

use tracker_session::Instant;

/// How far the time can go from the start of the group, each way.
pub const RANGE_S: f64 = 24.0 * 3_600.0;
/// The seconds that the time moves in each second of play.
const PLAY_RATE: f64 = 3_600.0;

/// A new one is at the start of the group and does not play.
#[derive(Debug, Default, Clone, Copy)]
pub struct Timeline {
    offset_s: f64,
    playing: bool,
}

impl Timeline {
    #[must_use]
    pub fn offset_s(self) -> f64 {
        self.offset_s
    }

    #[must_use]
    pub fn playing(self) -> bool {
        self.playing
    }

    /// Where the time is on the slider, from 0 at the left end to 1 at the right end.
    #[must_use]
    pub fn place(self) -> f64 {
        (self.offset_s + RANGE_S) / (2.0 * RANGE_S)
    }

    /// Plays or pauses. Play at the right end starts again from the left end.
    pub fn toggle_play(&mut self) {
        if self.offset_s >= RANGE_S {
            self.offset_s = -RANGE_S;
        }
        self.playing = !self.playing;
    }

    /// Moves the time on by `elapsed` of play. Play stops at the right end.
    pub fn advance(&mut self, elapsed: Duration) {
        if !self.playing {
            return;
        }
        self.offset_s = (self.offset_s + elapsed.as_secs_f64() * PLAY_RATE).min(RANGE_S);
        self.playing = self.offset_s < RANGE_S;
    }

    /// Pauses at the time nearest to `offset_s` that is in range.
    pub fn seek(&mut self, offset_s: f64) {
        self.offset_s = offset_s.clamp(-RANGE_S, RANGE_S);
        self.playing = false;
    }

    /// Pauses at the time of a place on the slider. See [`Timeline::place`].
    pub fn seek_place(&mut self, place: f64) {
        self.seek((2.0 * place - 1.0) * RANGE_S);
    }
}

/// The time from the start of the group, to the minute, such as `+1h 00m`.
#[must_use]
pub fn offset_label(offset_s: f64) -> String {
    let minutes = (offset_s.abs() / 60.0).round();
    let hours = (minutes / 60.0).floor();
    let sign = if offset_s < 0.0 && minutes > 0.0 {
        '-'
    } else {
        '+'
    };
    format!("{sign}{hours:.0}h {:02.0}m", minutes - 60.0 * hours)
}

/// The date and the time of day, to the minute.
#[must_use]
pub fn utc_label(time: Instant) -> String {
    let (year, month, day, hour, minute, _) = time.as_datetime();
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

/// The date and the time of day of an image, to the second. A part of a second is cut off.
#[must_use]
pub fn image_label(time: Instant) -> String {
    let (year, month, day, hour, minute, second) = time.as_datetime();
    let second = second.floor();
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    const HOUR_S: f64 = 3_600.0;

    fn playing_at(offset_s: f64) -> Timeline {
        let mut timeline = Timeline::default();
        timeline.seek(offset_s);
        timeline.toggle_play();
        timeline
    }

    fn seconds(seconds: f64) -> Duration {
        Duration::from_secs_f64(seconds)
    }

    fn assert_at(timeline: Timeline, offset_s: f64, playing: bool) {
        assert!(
            (timeline.offset_s() - offset_s).abs() < 1e-6 && timeline.playing() == playing,
            "{timeline:?} is not {offset_s} s, playing {playing}"
        );
    }

    #[test]
    fn starts_still_at_the_time_of_the_images() {
        let mut timeline = Timeline::default();
        timeline.advance(seconds(5.0));

        assert_at(timeline, 0.0, false);
        assert!((timeline.place() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn plays_an_hour_each_second_in_steps_of_any_length() {
        let mut timeline = playing_at(0.0);

        for step in [0.016, 0.5, 0.001, 1.483] {
            timeline.advance(seconds(step));
        }

        assert_at(timeline, 2.0 * HOUR_S, true);
    }

    #[test]
    fn stays_where_it_is_paused() {
        let mut timeline = playing_at(0.0);
        timeline.advance(seconds(1.0));

        timeline.toggle_play();
        timeline.advance(seconds(1.0));

        assert_at(timeline, HOUR_S, false);
    }

    #[rstest]
    #[case::just_before_the_end(0.999, RANGE_S - 3.6, true)]
    #[case::at_the_end(1.0, RANGE_S, false)]
    #[case::past_the_end(9.0, RANGE_S, false)]
    fn stops_at_the_end(#[case] played_s: f64, #[case] offset_s: f64, #[case] playing: bool) {
        let mut timeline = playing_at(RANGE_S - HOUR_S);

        timeline.advance(seconds(played_s));

        assert_at(timeline, offset_s, playing);
    }

    #[test]
    fn play_at_the_end_starts_again_from_the_other_end() {
        let mut timeline = playing_at(RANGE_S);

        assert_at(timeline, -RANGE_S, true);
        timeline.advance(seconds(1.0));
        assert_at(timeline, -RANGE_S + HOUR_S, true);
    }

    #[rstest]
    #[case::inside(HOUR_S, HOUR_S)]
    #[case::before_the_start(-RANGE_S - 1.0, -RANGE_S)]
    #[case::after_the_end(RANGE_S + 1.0, RANGE_S)]
    fn a_new_time_pauses_and_stays_in_range(#[case] wanted: f64, #[case] offset_s: f64) {
        let mut timeline = playing_at(0.0);

        timeline.seek(wanted);
        timeline.advance(seconds(1.0));

        assert_at(timeline, offset_s, false);
    }

    #[rstest]
    #[case::left_end(0.0, -RANGE_S)]
    #[case::middle(0.5, 0.0)]
    #[case::three_quarters(0.75, RANGE_S / 2.0)]
    #[case::right_end(1.0, RANGE_S)]
    #[case::left_of_the_slider(-3.0, -RANGE_S)]
    #[case::right_of_the_slider(3.0, RANGE_S)]
    fn a_place_on_the_slider_is_a_time(#[case] place: f64, #[case] offset_s: f64) {
        let mut timeline = playing_at(HOUR_S);

        timeline.seek_place(place);

        assert_at(timeline, offset_s, false);
        assert!((timeline.place() - place.clamp(0.0, 1.0)).abs() < 1e-9);
    }

    #[rstest]
    #[case(0.0, "+0h 00m")]
    #[case(HOUR_S, "+1h 00m")]
    #[case(-RANGE_S, "-24h 00m")]
    #[case(5_400.0, "+1h 30m")]
    #[case(-600.0, "-0h 10m")]
    #[case(29.0, "+0h 00m")]
    #[case(31.0, "+0h 01m")]
    #[case(-29.0, "+0h 00m")]
    #[case(3_599.0, "+1h 00m")]
    fn says_how_far_the_time_is(#[case] offset_s: f64, #[case] label: &str) {
        assert_eq!(offset_label(offset_s), label);
    }

    #[test]
    fn says_the_time_to_the_minute() {
        let time = Instant::from_datetime(2030, 1, 2, 3, 4, 59.0).unwrap();

        assert_eq!(utc_label(time), "2030-01-02 03:04 UTC");
    }

    #[rstest]
    #[case::whole(5.0, "2030-01-02 03:04:05 UTC")]
    #[case::a_part_of_a_second_is_cut(59.999, "2030-01-02 03:04:59 UTC")]
    #[case::none(0.0, "2030-01-02 03:04:00 UTC")]
    fn says_when_an_image_was_taken(#[case] second: f64, #[case] label: &str) {
        let time = Instant::from_datetime(2030, 1, 2, 3, 4, second).unwrap();

        assert_eq!(image_label(time), label);
    }
}
