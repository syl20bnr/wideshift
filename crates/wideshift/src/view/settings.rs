use super::*;
use crate::behavior::MAX_TRANSPARENCY_PERCENT;

fn option(
    key: &'static str,
    title: &str,
    detail: &str,
    on: bool,
    message: fn(bool) -> Message,
) -> Row<Message> {
    row()
        .child(
            group()
                .gap(ZERO)
                .child(Label::new(title).weight(Weight::Semibold))
                .child(Label::caption(detail).color(FAINT)),
        )
        .child(
            Switch::new(key, on)
                .label(title)
                .label_visible(false)
                .on_change(message),
        )
}

/// `cargo xtask notices` writes this file.
const THIRD_PARTY: &str = include_str!("../../../../THIRD-PARTY-NOTICES.txt");
/// The line between two licenses.
const NOTICE_RULE: &str =
    "\n========================================================================\n";

pub(super) fn card(title: &str, content: Column<Message>) -> View {
    let content = content.gap(MD);
    shimmer(
        Surface::new()
            .padding(Size::Lg)
            .child(group().gap(MD).child(section(title)).child(content)),
    )
}

impl App {
    pub(super) fn settings_page(&self) -> View {
        let s = &self.session.settings;
        let startup = group()
            .child(option(
                "login",
                "Start at login",
                "Be ready before your first match",
                s.startup_at_login,
                Message::Login,
            ))
            .child(option(
                "minimized",
                "Start in the tray",
                "Only the tray icon shows at login",
                s.startup_minimized,
                Message::Minimized,
            ));
        let feel = group()
            .child(option(
                "sounds",
                "Sounds",
                "Build up, drop and power down",
                s.sounds_enabled,
                Message::Sounds,
            ))
            .child(
                Slider::new("volume", s.sound_volume.into(), 0.0..=100.)
                    .label("Sound volume")
                    .step(5.)
                    .decimals(0)
                    .suffix("%")
                    .width(Length::Fill)
                    .disabled(!s.sounds_enabled)
                    .on_change(|percent| Message::Volume(percent as u8)),
            )
            .child(
                Slider::new(
                    "transparency",
                    s.window_transparency.into(),
                    0.0..=f64::from(MAX_TRANSPARENCY_PERCENT),
                )
                .label("Window transparency")
                .step(5.)
                .decimals(0)
                .suffix("%")
                .width(Length::Fill)
                .on_change(|percent| Message::Transparency(percent as u8)),
            );
        let about = group()
            .child(Label::caption(format!("v{VERSION}   ·   GPL-3.0-or-later")).color(FAINT))
            .child(
                row()
                    .child(
                        Button::new("Check for updates")
                            .key("check-update")
                            .intent(Intent::Primary)
                            .full_width(true)
                            .icon(Icon::Refresh)
                            .on_press(Message::CheckUpdate),
                    )
                    .child(
                        Button::new("GitHub")
                            .key("repository")
                            .emphasis(Emphasis::Soft)
                            .icon(Icon::ExternalLink)
                            .on_press(Message::Browse(REPOSITORY)),
                    ),
            )
            .child(self.third_party());
        let mut page = group();
        if let Some(problems) = self.problems() {
            page = page.child(problems);
        }
        let page = page
            .child(card("Startup", startup))
            .child(card("Feel", feel))
            .child(self.support_card())
            .child(card("About WideShift", about));
        self.page("settings-scroll", page)
    }

    /// The licenses of the software and fonts in WideShift.
    fn third_party(&self) -> Collapsible<Message> {
        let notices = Collapsible::new("third-party", "Third-party notices")
            .bare(true)
            .open(self.notices)
            .on_toggle(Message::Notices);
        if !self.notices {
            return notices;
        }
        // One label for each paragraph, so that only the visible ones are drawn.
        let mut text = group().padding_symmetric(ZERO, SM);
        for part in THIRD_PARTY.split(NOTICE_RULE) {
            for paragraph in part.split("\n\n").map(|p| p.trim_matches('\n')) {
                if !paragraph.is_empty() {
                    text = text.child(Label::caption(paragraph).color(FAINT));
                }
            }
            text = text.child(Divider::new());
        }
        notices.child(
            ScrollArea::new()
                .key("third-party-text")
                .width(Length::Fill)
                .height(Length::Pixels(260.))
                .child(text),
        )
    }
}
