use ueye::core::heading::TextAlign;

use super::*;
use crate::update::{Change, ChangeKind};

const RELEASES: &str = "https://github.com/syl20bnr/wideshift/releases";

fn version(caption: &str, number: &str, color: ColorRef) -> Column<Message> {
    group()
        .align(Align::Center)
        .gap(XS)
        .child(section(caption).color(FAINT))
        .child(
            Label::new(format!("v{number}"))
                .size(Size::Md)
                .weight(Weight::Semibold)
                .color(color),
        )
}

fn release_notes(changes: &[Change]) -> View {
    let mut notes = group().gap(LG).child(section("What’s new"));
    for kind in ChangeKind::ALL {
        let mut entries = changes.iter().filter(|c| c.kind == kind).peekable();
        if entries.peek().is_none() {
            continue;
        }
        let mut items = group().child(
            Badge::new(kind.title())
                .intent(Intent::Primary)
                .emphasis(Emphasis::Solid),
        );
        for change in entries {
            items = items.child(Label::new(&change.summary));
        }
        notes = notes.child(items);
    }
    shimmer(Surface::new().padding(Size::Lg).child(notes))
}

impl App {
    pub(super) fn update_card(&self) -> Option<View> {
        let release = self.updates.release()?;
        if self.updates.is_dismissed() {
            return None;
        }
        let details = group()
            .gap(ZERO)
            .child(Label::new("Update available").weight(Weight::Semibold))
            .child(Label::caption(format!("WideShift v{}", release.version)).color(FAINT));
        let review = Button::new("Review")
            .key("review-release")
            .size(Size::Sm)
            .intent(Intent::Primary)
            .trailing_icon(Icon::ArrowRight)
            .on_press(Message::Show(Page::Update));
        let dismiss = IconButton::new(Icon::Close, "Dismiss update")
            .key("dismiss-update")
            .size(Size::Sm)
            .intent(Intent::Neutral)
            .on_press(Message::DismissUpdate);
        Some(shimmer(
            Surface::new()
                .key("update-card")
                .padding_symmetric(Size::Lg, Size::Sm)
                .child(
                    row()
                        .child(
                            IconView::decorative(Icon::Download)
                                .size(Size::Lg)
                                .intent(Intent::Primary),
                        )
                        .child(details)
                        .child(review)
                        .child(dismiss),
                ),
        ))
    }

    pub(super) fn update_page(&self) -> View {
        let detail = |text: &str| Label::new(text).align(TextAlign::Center);
        let installed = version("Installed", VERSION, ColorRef::Role(ColorRole::Text));
        let info = group().align(Align::Center).gap(MD);
        let close = |label: &str| {
            page_button(label)
                .key("close-update")
                .emphasis(Emphasis::Soft)
                .full_width(true)
                .on_press(Message::Show(Page::Main))
        };
        let busy = |info: Column<Message>, text: &str| {
            info.child(
                Progress::new(None)
                    .bounce(true)
                    .show_value(false)
                    .intent(Intent::Primary)
                    .width(Length::Fill),
            )
            .child(detail(text))
        };
        let (title, info, footer) = match &self.updates.status {
            Status::Checking => (
                "Checking for updates",
                busy(
                    info.child(installed),
                    "Looking for a newer release on GitHub.",
                ),
                row().child(close("Run in background")),
            ),
            Status::Installing => (
                "Updating WideShift",
                busy(
                    info.child(installed),
                    "Downloading and verifying. WideShift restarts by itself.",
                ),
                row().child(close("Run in background")),
            ),
            Status::Current => (
                "You are up to date",
                info.child(installed)
                    .child(detail("You have the latest release.")),
                row().child(close("Done")),
            ),
            Status::Failed(error) => (
                "Update failed",
                info.child(
                    IconView::decorative(Icon::Warning)
                        .size(Size::Xl)
                        .intent(Intent::Warning),
                )
                .child(detail(error)),
                row().child(close("Done")).child(
                    page_button("Try again")
                        .key("try-again")
                        .icon(Icon::Refresh)
                        .intent(Intent::Primary)
                        .full_width(true)
                        .on_press(Message::CheckUpdate),
                ),
            ),
            Status::Available(release) => {
                let versions = row()
                    .child(installed)
                    .child(
                        IconView::decorative(Icon::ArrowRight)
                            .size(Size::Lg)
                            .intent(Intent::Primary),
                    )
                    .child(version("Available", &release.version, GREEN));
                let later = close("Later").on_press(Message::DismissUpdate);
                let mut footer = row().child(later);
                let text = match &release.obstacle {
                    Some(obstacle) => obstacle.as_str(),
                    None => {
                        footer = footer.child(
                            page_button("Update & restart")
                                .key("install-update")
                                .icon(Icon::Download)
                                .intent(Intent::Primary)
                                .full_width(true)
                                .disabled(self.session.is_switching())
                                .on_press(Message::InstallUpdate),
                        );
                        "WideShift restarts by itself and stays in the mode you are in."
                    }
                };
                (
                    "Update available",
                    info.child(versions).child(detail(text)),
                    footer,
                )
            }
        };
        let mut page = group()
            .child(
                group()
                    .align(Align::Center)
                    .child(display(title).size(Size::Md)),
            )
            .child(shimmer(Surface::new().padding(Size::Lg).child(info)))
            .child(footer);
        if let Status::Available(release) = &self.updates.status
            && !release.changes.is_empty()
        {
            page = page.child(release_notes(&release.changes));
        }
        let notes = page_button("Release notes on GitHub")
            .key("release-notes")
            .full_width(true)
            .icon(Icon::ExternalLink)
            .emphasis(Emphasis::Ghost)
            .on_press(Message::Browse(RELEASES));
        self.page("update-scroll", page.child(notes))
    }
}
