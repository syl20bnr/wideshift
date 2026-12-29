//! The window frame, colors and fonts of WideShift.
mod shimmer;

pub use shimmer::{ring, shimmer};
use std::sync::Once;
use ueye::{
    core::{
        font::{FamilyName, FileWeight, FontBytes, FontFile, FontLibrary, FontSource, Typeface},
        heading::FontRole,
        theme::{ColorRole, Space},
        token::Insets,
    },
    host::HostOptions,
    prelude::*,
    primitives::{Length as PrimitiveLength, Panel},
    state::WindowControlPosition,
};

use crate::NAME;

pub const PURPLE: ColorRef = ColorRef::Custom(Color::from_rgb(0x8b, 0x6c, 0xff));
pub const LILAC: ColorRef = ColorRef::Custom(Color::from_rgb(0xcf, 0xc3, 0xff));
pub const GREEN: ColorRef = ColorRef::Custom(Color::from_rgb(0x5d, 0xff, 0xab));
pub const ORANGE: ColorRef = ColorRef::Custom(Color::from_rgb(0xff, 0x9b, 0x47));
pub const INK: ColorRef = ColorRef::Custom(Color::from_rgb(0x07, 0x06, 0x0e));
pub const FAINT: ColorRef = ColorRef::Role(ColorRole::TextFaint);
/// For the credit, which stays behind everything else.
pub const DIM: ColorRef = ColorRef::Custom(Color::from_rgb(0x6b, 0x66, 0x84));

pub const XS: Space = Space::Named(Size::Xs);
pub const SM: Space = Space::Named(Size::Sm);
pub const MD: Space = Space::Named(Size::Md);
pub const LG: Space = Space::Named(Size::Lg);

/// The bundled theme, with its heading typeface registered.
pub fn theme() -> ThemeConfig {
    register_logo_font();
    ThemeConfig::from_json(include_str!("../../../theme.json")).expect("bundled theme")
}

pub fn register_logo_font() {
    static MICHROMA: Once = Once::new();
    MICHROMA.call_once(|| {
        let bytes = include_bytes!("../../../brand/fonts/Michroma-Regular.ttf");
        FontLibrary::register(Typeface {
            name: FamilyName::from_name("Michroma"),
            files: vec![FontFile {
                source: FontSource::Embedded(FontBytes::from_static(bytes)),
                index: 0,
                weight: FileWeight::Static(Weight::Regular),
            }],
        });
    });
}

pub fn options() -> HostOptions {
    const WIDTH: f32 = 540.;
    HostOptions {
        title: NAME.into(),
        app_id: Some("wideshift".into()),
        icon: Some(include_bytes!("../assets/app.png").as_slice().into()),
        centered: true,
        size: (WIDTH, 768.),
        min_size: Some((WIDTH, 454.)),
        fixed_width: true,
        theme: theme(),
        windows_corner_cut: 12,
        ..Default::default()
    }
}

/// Text in the typeface of the logo.
pub fn display<M>(text: impl Into<String>) -> Label<M> {
    Label::new(text).family(FontRole::Display)
}

fn wordmark<M: 'static>() -> Row<M> {
    Row::new()
        .align(Align::Center)
        .gap(Space::Custom(2.))
        .child(display("WIDE").size(Size::Md).color(GREEN))
        .child(display("SHIFT").size(Size::Md).color(PURPLE))
}

pub fn shell<M: Clone + 'static>(
    content: impl Into<Element<M>>,
    footer: impl Into<Element<M>>,
    actions: impl IntoIterator<Item = IconButton<M>>,
    gaming: bool,
) -> Element<M> {
    let content = Column::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .gap(Space::Custom(0.))
        .child(content)
        .child(footer);
    let shell = Shell::new(content).padding(Space::Custom(0.));
    // Only the contents of the draggable bar are inset, so the caption
    // buttons stay put as the page scrolls.
    let room = ueye::state::window_titlebar();
    let right = match room {
        Some(room) if room.right > 0. => {
            // Ueye scales minimize, close and 24 points of drag space together.
            // The middle of the bar already drags, so reserve just the buttons.
            let strip = 2. * WindowControlPosition::TopRight.button_width_points();
            room.right * strip / (strip + 24.)
        }
        _ => 12.,
    };
    let mark = ueye::primitives::Icon::svg(include_bytes!("../../../brand/mark.svg").as_slice())
        .own_colors(true)
        .size(Size::Xxl);
    let mut bar = Row::new()
        .width(Length::Fill)
        .align(Align::Center)
        .gap(SM)
        .child(mark)
        .child(Column::new().width(Length::Fill).child(wordmark()));
    for button in actions {
        bar = bar.child(button);
    }
    let inset = SM;
    let header = Panel::new(bar)
        .width(PrimitiveLength::FILL)
        .padding(Insets::new(
            inset,
            Space::Custom(right),
            inset,
            Space::Custom(24.),
        ))
        .window_titlebar(true)
        .center_window_controls(true)
        .key("titlebar");
    shimmer::window(shell.header(header), gaming)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_can_shrink_vertically_but_cannot_maximize() {
        let window = options();
        let (min_width, min_height) = window.min_size.unwrap();
        assert!(window.fixed_width);
        assert_eq!(window.size.0, min_width);
        assert_eq!(min_height, 454.);
        assert!(window.size.1 > min_height);
    }
}
