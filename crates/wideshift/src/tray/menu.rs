//! What the menu in the notification area offers.
use tray_icon::menu::{CheckMenuItem, ContextMenu as _, Menu, MenuId, MenuItem, Submenu};
use tray_icon::menu::{IsMenuItem, PredefinedMenuItem, Result};
use windows::Win32::UI::WindowsAndMessaging::{HMENU, SetMenuDefaultItem};

use super::{
    Command,
    paint::{Glyph, Look},
};
use crate::{display::Resolution, session::Phase, settings::FeatureChoices, view::Feature};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Update {
    Checking,
    Installing,
    /// The version to update to.
    Available(String),
    Failed,
}

/// Everything the menu shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub desktop: Option<Resolution>,
    /// The resolution that Gaming Mode sets or has set.
    pub game: Option<Resolution>,
    pub features: FeatureChoices,
    pub editable: bool,
    pub sounds: bool,
    pub update: Option<Update>,
}

pub(super) enum Row {
    Item(Item),
    Group(Item, Vec<Item>),
    Line,
}

pub(super) struct Item {
    text: String,
    /// Shows in a frame at the end of the row.
    badge: Option<String>,
    glyph: Option<Glyph>,
    /// Rows without a command only tell something.
    command: Option<Command>,
    /// Whether it is on, for rows that can be.
    on: Option<bool>,
}

impl Item {
    fn new(text: impl Into<String>, glyph: Glyph, command: impl Into<Option<Command>>) -> Self {
        Self {
            text: text.into(),
            badge: None,
            glyph: Some(glyph),
            command: command.into(),
            on: None,
        }
    }

    fn badge(mut self, badge: Option<impl ToString>) -> Self {
        self.badge = badge.map(|badge| badge.to_string());
        self
    }

    fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }

    fn text(&self) -> String {
        match &self.badge {
            Some(badge) => format!("{}\t{badge}", self.text),
            None => self.text.clone(),
        }
    }

    fn look(&self) -> Look {
        Look {
            glyph: self.glyph,
            toggle: self.on.is_some(),
            group: false,
        }
    }
}

impl Status {
    fn summary(&self) -> String {
        let (mode, resolution) = match self.phase {
            Phase::Desktop | Phase::EnterPressed => ("Desktop Mode", self.desktop),
            Phase::Gaming | Phase::RestorePressed => ("Gaming Mode", self.game.or(self.desktop)),
            Phase::Restoring => ("Returning to the desktop…", None),
            Phase::Countdown(_) | Phase::Activating => ("Entering Gaming Mode…", None),
        };
        match resolution {
            Some(resolution) => format!("{mode}   ·   {resolution}"),
            None => mode.into(),
        }
    }

    pub fn tooltip(&self) -> String {
        let update = match &self.update {
            Some(Update::Available(version)) => format!("\nUpdate available: v{version}"),
            _ => String::new(),
        };
        format!("{}\n{}{update}", crate::NAME, self.summary())
    }

    fn modes(&self) -> [Item; 2] {
        let switch = (!self.phase.is_busy()).then_some(Command::Switch);
        let mut desktop = Item::new("Desktop Mode", Glyph::Desktop, None);
        let mut gaming = Item::new("Gaming Mode", Glyph::Game, None);
        match self.phase {
            Phase::Desktop | Phase::EnterPressed => {
                desktop = desktop.on(true);
                gaming.text = "Enter Gaming Mode".into();
                gaming.command = switch;
            }
            Phase::Countdown(digit) => gaming.text = format!("Entering in {digit}…"),
            Phase::Activating => gaming.text = "Entering…".into(),
            Phase::Gaming | Phase::RestorePressed => {
                gaming = gaming.on(true);
                desktop.text = "Return to Desktop Mode".into();
                desktop.command = switch;
            }
            Phase::Restoring => desktop.text = "Returning…".into(),
        }
        // The mode in use has its light at the end of the row.
        for (item, resolution) in [(&mut desktop, self.desktop), (&mut gaming, self.game)] {
            if item.on.is_none() {
                item.badge = resolution.map(|resolution| resolution.to_string());
            }
        }
        [desktop, gaming]
    }

    fn loadout(&self) -> Row {
        let f = &self.features;
        let items = [
            (
                "Hide taskbar",
                Glyph::Taskbar,
                f.taskbar_auto_hide,
                Feature::Taskbar,
            ),
            (
                "Hide desktop icons",
                Glyph::Icons,
                f.desktop_icons,
                Feature::Icons,
            ),
            (
                "Black wallpaper",
                Glyph::Wallpaper,
                f.desktop_background,
                Feature::Wallpaper,
            ),
            (
                "Minimize windows",
                Glyph::Windows,
                f.minimize_all_windows,
                Feature::Windows,
            ),
            (
                "Switch resolution",
                Glyph::Desktop,
                f.change_resolution,
                Feature::Resolution,
            ),
            (
                "Switch audio",
                Glyph::Sound,
                f.change_output_device,
                Feature::Output,
            ),
        ]
        .map(|(text, glyph, on, feature)| {
            let command = self.editable.then_some(Command::Feature(feature));
            Item::new(text, glyph, command).on(on)
        });
        let on = items.iter().filter(|item| item.on == Some(true)).count();
        let title = format!("Loadout   ·   {on} of {}", items.len());
        Row::Group(Item::new(title, Glyph::Loadout, None), items.into())
    }

    pub(super) fn rows(&self) -> Vec<Row> {
        let mut summary = Item::new(self.summary(), Glyph::Desktop, None);
        summary.glyph = None;
        let mut rows = vec![
            Row::Item(Item::new("Open WideShift", Glyph::Mark, Command::Open)),
            Row::Item(summary),
            Row::Line,
        ];
        rows.extend(self.modes().map(Row::Item));
        if self.phase == Phase::Desktop && self.game.is_some() {
            rows.push(Row::Item(Item::new(
                "Enter Gaming Mode, keep resolution",
                Glyph::Keep,
                Command::SwitchWithoutResolution,
            )));
        }
        rows.extend([
            Row::Line,
            self.loadout(),
            Row::Item(Item::new("Sounds", Glyph::Sound, Command::Sounds).on(self.sounds)),
            Row::Item(Item::new("Settings…", Glyph::Settings, Command::Settings)),
            Row::Line,
        ]);
        if let Some(update) = &self.update {
            let (text, version) = match update {
                Update::Checking => ("Checking for updates…", None),
                Update::Installing => ("Updating WideShift…", None),
                Update::Available(version) => ("Update available", Some(format!("v{version}"))),
                Update::Failed => ("Update failed", None),
            };
            let item = Item::new(text, Glyph::Update, Command::ReviewUpdate);
            rows.push(Row::Item(item.badge(version)));
        }
        if !matches!(self.update, Some(Update::Checking | Update::Installing)) {
            rows.push(Row::Item(Item::new(
                "Check for updates…",
                Glyph::Check,
                Command::CheckUpdate,
            )));
        }
        rows.push(Row::Item(Item::new(
            "Quit WideShift",
            Glyph::Quit,
            Command::Quit,
        )));
        rows
    }
}

pub(super) struct Built {
    pub popup: Menu,
    /// How to paint each row, with the rows of a group behind their group.
    pub looks: Vec<Look>,
    pub commands: Vec<(MenuId, Command)>,
}

pub(super) fn build(rows: &[Row]) -> Result<Built> {
    let mut built = Built {
        popup: Menu::new(),
        looks: Vec::new(),
        commands: Vec::new(),
    };
    for row in rows {
        match row {
            Row::Line => {
                built.looks.push(Look::default());
                built.popup.append(&PredefinedMenuItem::separator())?;
            }
            Row::Item(item) => {
                let item = built.item(item);
                built.popup.append(item.as_ref())?;
            }
            Row::Group(title, items) => {
                let group = Submenu::new(title.text(), true);
                built.looks.push(Look {
                    group: true,
                    ..title.look()
                });
                for item in items {
                    group.append(built.item(item).as_ref())?;
                }
                built.popup.append(&group)?;
            }
        }
    }
    // The action of a double click, which Windows shows in bold where the
    // menu keeps the colors of the system.
    let _ = unsafe { SetMenuDefaultItem(HMENU(built.popup.hpopupmenu() as *mut _), 0, 1) };
    Ok(built)
}

impl Built {
    fn item(&mut self, item: &Item) -> Box<dyn IsMenuItem> {
        self.looks.push(item.look());
        let enabled = item.command.is_some();
        let native: Box<dyn IsMenuItem> = match item.on {
            Some(on) => Box::new(CheckMenuItem::new(item.text(), enabled, on, None)),
            None => Box::new(MenuItem::new(item.text(), enabled, None)),
        };
        if let Some(command) = item.command {
            self.commands.push((native.id().clone(), command));
        }
        native
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn sample(phase: Phase) -> Status {
        Status {
            phase,
            desktop: Some(Resolution::new(3440, 1440)),
            game: Some(Resolution::new(2560, 1440)),
            features: FeatureChoices::default(),
            editable: phase == Phase::Desktop,
            sounds: true,
            update: None,
        }
    }

    /// The text and command of every row, without the lines.
    fn entries(status: &Status) -> Vec<(String, Option<Command>)> {
        let mut entries = Vec::new();
        for row in status.rows() {
            match row {
                Row::Line => {}
                Row::Item(item) => entries.push((item.text(), item.command)),
                Row::Group(title, items) => {
                    entries.push((title.text(), None));
                    entries.extend(items.iter().map(|item| (item.text(), item.command)));
                }
            }
        }
        entries
    }

    fn command(status: &Status, text: &str) -> Option<Command> {
        let entries = entries(status);
        let entry = entries.iter().find(|(found, _)| found == text);
        entry.unwrap_or_else(|| panic!("{text} in {entries:?}")).1
    }

    #[test]
    fn only_the_other_mode_can_be_entered() {
        let desktop = sample(Phase::Desktop);
        assert_eq!(command(&desktop, "Desktop Mode"), None);
        assert_eq!(
            command(&desktop, "Enter Gaming Mode\t2560 × 1440"),
            Some(Command::Switch)
        );
        let gaming = sample(Phase::Gaming);
        assert_eq!(command(&gaming, "Gaming Mode"), None);
        assert_eq!(
            command(&gaming, "Return to Desktop Mode\t3440 × 1440"),
            Some(Command::Switch)
        );
        for phase in [Phase::Countdown(2), Phase::Activating, Phase::Restoring] {
            let entries = entries(&sample(phase));
            assert!(entries.iter().all(|(_, c)| *c != Some(Command::Switch)));
        }
        command(&sample(Phase::Countdown(2)), "Entering in 2…\t2560 × 1440");
    }

    #[test]
    fn the_resolution_can_stay_only_where_it_would_change() {
        let keeps = |status: &Status| {
            let keep = Some(Command::SwitchWithoutResolution);
            entries(status).iter().any(|(_, command)| *command == keep)
        };
        let mut status = sample(Phase::Desktop);
        assert!(keeps(&status));
        status.game = None;
        assert!(!keeps(&status));
        assert!(!keeps(&sample(Phase::Gaming)));
    }

    #[test]
    fn the_loadout_is_locked_while_it_is_in_use() {
        let taskbar = Some(Command::Feature(Feature::Taskbar));
        let mut status = sample(Phase::Desktop);
        assert_eq!(command(&status, "Hide taskbar"), taskbar);
        command(&status, "Loadout   ·   5 of 6");
        status.editable = false;
        assert_eq!(command(&status, "Hide taskbar"), None);
    }

    #[test]
    fn an_update_is_one_click_away() {
        let mut status = sample(Phase::Gaming);
        assert_eq!(status.tooltip(), "WideShift\nGaming Mode   ·   2560 × 1440");
        status.update = Some(Update::Available("5.0.0".into()));
        assert_eq!(
            command(&status, "Update available\tv5.0.0"),
            Some(Command::ReviewUpdate)
        );
        assert!(status.tooltip().ends_with("Update available: v5.0.0"));
        status.update = Some(Update::Checking);
        let entries = entries(&status);
        assert!(
            entries
                .iter()
                .all(|(_, c)| *c != Some(Command::CheckUpdate))
        );
    }

    #[test]
    fn every_row_has_a_look_and_every_command_an_item() {
        let status = sample(Phase::Desktop);
        let built = build(&status.rows()).unwrap();
        let lines = status
            .rows()
            .iter()
            .filter(|r| matches!(r, Row::Line))
            .count();
        let entries = entries(&status);
        assert_eq!(built.looks.len(), entries.len() + lines);
        let commands = entries.iter().filter_map(|(_, command)| *command);
        assert!(
            built
                .commands
                .iter()
                .map(|(_, command)| *command)
                .eq(commands)
        );
    }
}
