//! The look of the window: its colours, its controls and the marks that name each line.
//!
//! Greys carry the window. A colour in it always means a mark on a picture or an orbit.

use std::sync::Arc;

use gpui::{Div, ElementId, FontFeatures, SharedString, Stateful, div, prelude::*, px, rgb};

use crate::{
    globe::{CATALOGUE, FITTED},
    overlay::{BOX_COLOUR, STREAK_COLOUR},
};

pub const BACKGROUND: u32 = 0x0012_1316;
pub const PANEL: u32 = 0x0018_191d;
/// A selected row, and a button.
pub const RAISED: u32 = 0x0026_282e;
const HOVER: u32 = 0x0021_2328;
const BUTTON_HOVER: u32 = 0x0030_333a;
pub const LINE: u32 = 0x002a_2c32;
pub const TEXT: u32 = 0x00ed_eded;
pub const SECONDARY: u32 = 0x00a8_aab0;
/// The quietest grey. It keeps 4.5 to 1 contrast on each dark fill but that of a hovered button.
pub const MUTED: u32 = 0x008c_8f98;
const PRIMARY_HOVER: u32 = 0x00ff_ffff;
const KEY_LINE: u32 = 0x003d_4048;
/// The key on a button, which must still be read when the button is hovered.
const BUTTON_KEY: u32 = SECONDARY;
/// A keycap on the light fill of a primary button.
const PRIMARY_KEY: u32 = 0x0055_565c;
const PRIMARY_KEY_LINE: u32 = 0x00bd_bdc0;
pub const CONTROL_HEIGHT: f32 = 28.0;
/// The height of the line that names a part of the window.
const HEADING_HEIGHT: f32 = 44.0;
/// The room of a swatch, so that the words after swatches line up.
pub const SWATCH_WIDTH: f32 = 18.0;

/// A thing that the picture or the globe draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Box,
    Streak,
    /// Where the catalogue puts the object.
    Place,
    CatalogueOrbit,
    FittedOrbit,
}

impl Mark {
    fn colour(self) -> u32 {
        match self {
            Self::Box => BOX_COLOUR,
            Self::Streak => STREAK_COLOUR,
            Self::Place | Self::CatalogueOrbit => CATALOGUE,
            Self::FittedOrbit => FITTED,
        }
    }
}

/// Figures of one width, so that numbers in columns line up and a changing one stays still.
pub fn tabular_figures() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

/// The shape and colour of `mark`, as it is drawn. It is grey when `on` is false.
pub fn swatch(mark: Mark, on: bool) -> Div {
    let colour = rgb(if on { mark.colour() } else { MUTED });
    let shape = match mark {
        Mark::Box => div().size(px(10.0)).border_1().border_color(colour),
        Mark::Streak => div().w(px(14.0)).h(px(2.0)).bg(colour),
        Mark::Place => div()
            .size(px(10.0))
            .rounded_full()
            .border_1()
            .border_color(colour),
        Mark::CatalogueOrbit => div().w(px(SWATCH_WIDTH)).h(px(2.0)).bg(colour),
        // Three dashes, as the line on the globe is dashed.
        Mark::FittedOrbit => div()
            .flex()
            .gap(px(3.0))
            .children((0..3).map(|_| div().w(px(4.0)).h(px(2.0)).bg(colour))),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(SWATCH_WIDTH))
        .child(shape)
}

/// The line that names a part of the window.
pub fn heading(name: &'static str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .h(px(HEADING_HEIGHT))
        .px_3()
        .text_xs()
        .text_color(rgb(MUTED))
        .child(name)
}

/// A button with the key that does the same. Only the next step is `primary`: its light fill
/// makes it stand out.
pub fn button(
    id: impl Into<ElementId>,
    label: &'static str,
    key: &'static str,
    primary: bool,
) -> Stateful<Div> {
    let button = control().id(id).cursor_pointer().px_3().gap_2();
    let (button, key) = if primary {
        let button = button
            .bg(rgb(TEXT))
            .border_color(rgb(TEXT))
            .text_color(rgb(BACKGROUND))
            .hover(|style| style.bg(rgb(PRIMARY_HOVER)));
        (button, keycap(key, PRIMARY_KEY, PRIMARY_KEY_LINE))
    } else {
        let button = button
            .bg(rgb(RAISED))
            .hover(|style| style.bg(rgb(BUTTON_HOVER)));
        (button, keycap(key, BUTTON_KEY, KEY_LINE))
    };
    button.child(label).child(key)
}

/// A button that does nothing now.
pub fn disabled_button(label: &'static str, key: &'static str) -> Div {
    control()
        .px_3()
        .gap_2()
        .text_color(rgb(MUTED))
        .child(label)
        .child(keycap(key, MUTED, LINE))
}

/// A button that shows or hides `mark`. It is filled while the mark is shown.
pub fn toggle(
    id: impl Into<ElementId>,
    mark: Mark,
    label: &'static str,
    key: &'static str,
    on: bool,
) -> Stateful<Div> {
    control()
        .id(id)
        .cursor_pointer()
        .px_2()
        .gap_1()
        .when_else(
            on,
            |toggle| toggle.bg(rgb(RAISED)),
            |toggle| {
                toggle
                    .text_color(rgb(MUTED))
                    .hover(|style| style.bg(rgb(HOVER)))
            },
        )
        .child(swatch(mark, on))
        .child(label)
        .child(keycap(key, MUTED, KEY_LINE))
}

/// The number of one image of a group.
pub fn tab(
    id: impl Into<ElementId>,
    number: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let tab = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        // The list of tabs shows whole rows of this height.
        .h(px(CONTROL_HEIGHT))
        .min_w(px(CONTROL_HEIGHT))
        .px_1()
        .rounded_md();
    selectable(tab, selected).child(number.into())
}

/// Colours `element` as selected, or else gives it a hover colour. A selected element has no
/// hover colour, because that would replace the colour of the selection.
pub fn selectable(element: Stateful<Div>, selected: bool) -> Stateful<Div> {
    element.cursor_pointer().when_else(
        selected,
        |element| element.bg(rgb(RAISED)),
        |element| element.hover(|style| style.bg(rgb(HOVER))),
    )
}

fn control() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(CONTROL_HEIGHT))
        .rounded_md()
        .border_1()
        .border_color(rgb(LINE))
}

fn keycap(key: &'static str, colour: u32, line: u32) -> Div {
    div()
        .px_1()
        .rounded(px(4.0))
        .border_1()
        .border_color(rgb(line))
        .text_xs()
        .text_color(rgb(colour))
        .child(key)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// The relative luminance of a colour, as WCAG 2 gives it.
    fn luminance(colour: u32) -> f64 {
        let [_, red, green, blue] = colour.to_be_bytes();
        let linear = |part: u8| {
            let part = f64::from(part) / 255.0;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }

    #[rstest]
    #[case::words(TEXT, &[BACKGROUND, PANEL, RAISED, HOVER, BUTTON_HOVER])]
    #[case::second_words(SECONDARY, &[BACKGROUND, PANEL, RAISED])]
    #[case::quiet_words(MUTED, &[BACKGROUND, PANEL, RAISED, HOVER])]
    #[case::key_of_a_button(BUTTON_KEY, &[RAISED, BUTTON_HOVER])]
    #[case::words_of_the_next_step(BACKGROUND, &[TEXT, PRIMARY_HOVER])]
    #[case::key_of_the_next_step(PRIMARY_KEY, &[TEXT, PRIMARY_HOVER])]
    fn text_can_be_read_on_each_of_its_fills(#[case] text: u32, #[case] fills: &[u32]) {
        for &fill in fills {
            let (one, other) = (luminance(text), luminance(fill));
            let ratio = (one.max(other) + 0.05) / (one.min(other) + 0.05);

            assert!(ratio >= 4.5, "{text:06x} on {fill:06x} is {ratio:.2} to 1");
        }
    }
}
