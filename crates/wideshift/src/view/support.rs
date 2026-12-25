//! The invitation to sponsor WideShift, in the settings and once by itself.
use super::{settings::card, sponsors::SPONSORS, *};
use crate::chrome::ring;
use ueye::{
    core::{heading::TextAlign, token::Corner},
    primitives::{CommonBuilder, Image, ImageFit, Length as Extent, Stack},
    tree::ImageSource,
};

pub(super) const SPONSOR: &str = "https://github.com/sponsors/syl20bnr";
const PICTURE: f32 = 44.;
/// The picture with the light around it.
const RING: f32 = 56.;
const PER_ROW: usize = 6;

fn sponsor(place: usize, (url, picture): (&'static str, &'static [u8])) -> View {
    let login = url.rsplit('/').next().unwrap_or(url);
    let picture = Image::new(ImageSource::Bytes {
        name: format!("{login}.png"),
        mime: "image/png".into(),
        bytes: picture.into(),
    })
    .decorative()
    .fit(ImageFit::Cover)
    .corners(Corner::custom(PICTURE / 2.))
    .width(Extent::Px(PICTURE))
    .height(Extent::Px(PICTURE));
    let face = Stack::z()
        .width(Extent::Px(RING))
        .height(Extent::Px(RING))
        .child(
            Column::new()
                .padding(Space::Custom((RING - PICTURE) / 2.))
                .child(picture),
        )
        .child(ring(place));
    Pressable::new(face)
        .key(login)
        .label(format!("GitHub, {login}"))
        .tooltip(format!("@{login}"))
        .on_press(Message::Browse(url))
        .into()
}

fn sponsors() -> View {
    // Rows of about the same length.
    let rows = SPONSORS.len().div_ceil(PER_ROW).max(1);
    let mut faces = group().align(Align::Center);
    let people: Vec<_> = SPONSORS.iter().copied().enumerate().collect();
    for people in people.chunks(people.len().div_ceil(rows).max(1)) {
        faces = faces.child(
            Row::new()
                .gap(SM)
                .children(people.iter().map(|&(place, person)| sponsor(place, person))),
        );
    }
    group()
        .align(Align::Center)
        .gap(MD)
        .child(section("Thank you to my amazing sponsors!"))
        .child(faces)
        .into()
}

fn centered(text: &str) -> Label<Message> {
    Label::new(text).align(TextAlign::Center)
}

fn invitation() -> Column<Message> {
    group()
        .gap(MD)
        .align(Align::Center)
        .child(centered(
            "WideShift is free and open source. If it makes your game nights a little better, you can sponsor me on GitHub. Every bit helps!",
        ))
        .child(
            Button::new("Sponsor me on GitHub")
                .key("sponsor")
                .size(Size::Lg)
                .full_width(true)
                .intent(Intent::Primary)
                .icon(Icon::Heart)
                .on_press(Message::Sponsor),
        )
}

impl App {
    pub(super) fn support_card(&self) -> View {
        let content = group()
            .align(Align::Center)
            .child(invitation())
            .child(sponsors());
        card("Support WideShift", content)
    }

    /// WideShift shows this page once, after a week.
    pub(super) fn support_page(&self) -> View {
        let week = group()
            .gap(LG)
            .align(Align::Center)
            .child(centered(
                "Your ultrawide has been shifting in and out of the game for a whole week. How cool is that?!",
            ))
            .child(invitation())
            .child(
                centered(
                    "And the best part: this is the only time WideShift will ever ask on this computer. Promise!",
                )
                .color(FAINT),
            )
            .child(sponsors());
        let page = group()
            .child(
                group()
                    .align(Align::Center)
                    .child(display("One week together!").size(Size::Md)),
            )
            .child(shimmer(Surface::new().padding(Size::Lg).child(week)));
        let close = page_button("Keep shifting")
            .key("close-support")
            .emphasis(Emphasis::Soft)
            .full_width(true)
            .on_press(Message::Show(Page::Main));
        // The way out stays in sight in a small window.
        group()
            .height(Length::Fill)
            .gap(ZERO)
            .child(self.page("support-scroll", page))
            .child(
                group()
                    .padding_symmetric(Space::Custom(24.), SM)
                    .child(close),
            )
            .into()
    }
}
