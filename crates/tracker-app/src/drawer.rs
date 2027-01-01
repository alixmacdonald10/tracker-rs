//! Whether the globe is out. It slides in from the right edge of the window.

/// The globe does not show until it first has something to show. After that you can hide it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Drawer {
    #[default]
    Unopened,
    Open,
    Hidden,
}

impl Drawer {
    /// How far out the globe is to be, from 0 to 1. `None` until it first opens.
    pub fn out(self) -> Option<f32> {
        match self {
            Self::Unopened => None,
            Self::Open => Some(1.0),
            Self::Hidden => Some(0.0),
        }
    }

    /// Opens a globe that never opened, when there are streaks to show. One that you hid stays
    /// hidden.
    pub fn reveal(&mut self, streaks: usize) {
        if *self == Self::Unopened && streaks > 0 {
            *self = Self::Open;
        }
    }

    /// Hides an open globe, or shows a hidden one. One that never opened stays so.
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Unopened => Self::Unopened,
            Self::Open => Self::Hidden,
            Self::Hidden => Self::Open,
        };
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[test]
    fn starts_unopened() {
        assert_eq!(Drawer::default(), Drawer::Unopened);
    }

    #[rstest]
    #[case::the_first_streaks(Drawer::Unopened, 2, Drawer::Open)]
    #[case::no_streak(Drawer::Unopened, 0, Drawer::Unopened)]
    #[case::already_open(Drawer::Open, 3, Drawer::Open)]
    #[case::open_on_a_group_with_none(Drawer::Open, 0, Drawer::Open)]
    #[case::hidden_by_hand(Drawer::Hidden, 3, Drawer::Hidden)]
    fn reveals_only_a_globe_that_never_opened(
        #[case] mut drawer: Drawer,
        #[case] streaks: usize,
        #[case] after: Drawer,
    ) {
        drawer.reveal(streaks);

        assert_eq!(drawer, after);
    }

    #[rstest]
    #[case::not_there(Drawer::Unopened, None)]
    #[case::all_the_way(Drawer::Open, Some(1.0))]
    #[case::away(Drawer::Hidden, Some(0.0))]
    fn says_how_far_out_it_is(#[case] drawer: Drawer, #[case] out: Option<f32>) {
        assert_eq!(drawer.out(), out);
    }

    #[rstest]
    #[case::nothing_to_show_yet(Drawer::Unopened, Drawer::Unopened)]
    #[case::hides(Drawer::Open, Drawer::Hidden)]
    #[case::shows(Drawer::Hidden, Drawer::Open)]
    fn toggles_a_globe_that_has_opened(#[case] mut drawer: Drawer, #[case] after: Drawer) {
        drawer.toggle();

        assert_eq!(drawer, after);
    }
}
