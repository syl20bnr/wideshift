//! The icon and menu in the notification area.
mod menu;
mod paint;

use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver, Sender},
};

use tray_icon::{
    Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{MenuEvent, MenuId},
};

use crate::{session::Phase, view::Feature};
pub use menu::{Status, Update};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Open,
    Settings,
    Switch,
    SwitchWithoutResolution,
    Feature(Feature),
    Sounds,
    ReviewUpdate,
    CheckUpdate,
    Quit,
}

/// Which command each item of the current menu sends.
type Commands = Arc<Mutex<Vec<(MenuId, Command)>>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Light {
    Desktop,
    Bright,
    Dim,
    Gaming,
}

impl Light {
    fn new(phase: Phase, bright: bool) -> Self {
        match phase {
            Phase::Desktop | Phase::EnterPressed => Self::Desktop,
            Phase::Gaming | Phase::RestorePressed => Self::Gaming,
            _ if bright => Self::Bright,
            _ => Self::Dim,
        }
    }

    fn icon(self) -> Result<Icon, String> {
        let png = match self {
            Self::Desktop => include_bytes!("../assets/tray-desktop.png").as_slice(),
            Self::Bright => include_bytes!("../assets/tray-activating.png"),
            Self::Dim => include_bytes!("../assets/tray-activating-dim.png"),
            Self::Gaming => include_bytes!("../assets/tray-gaming.png"),
        };
        let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .map_err(|error| error.to_string())?
            .into_rgba8();
        let (width, height) = image.dimensions();
        Icon::from_rgba(image.into_raw(), width, height).map_err(|error| error.to_string())
    }
}

pub struct Tray {
    icon: TrayIcon,
    /// The menu paints its background with this brush until the next menu.
    brush: Option<paint::Brush>,
    commands: Commands,
    light: Light,
    shown: Option<Status>,
}

impl Tray {
    /// Builds the icon on the thread of the window. `wake` runs after each
    /// command.
    pub fn new(
        wake: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Result<(Self, Sender<Command>, Receiver<Command>), String> {
        let (sender, receiver) = mpsc::channel();
        let commands = Commands::default();
        listen(sender.clone(), commands.clone(), wake);
        let icon = TrayIconBuilder::new()
            .with_tooltip(crate::NAME)
            .with_icon(Light::Desktop.icon()?)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|error| error.to_string())?;
        let tray = Self {
            icon,
            brush: None,
            commands,
            light: Light::Desktop,
            shown: None,
        };
        Ok((tray, sender, receiver))
    }

    pub fn show(&mut self, status: Status, bright: bool) -> Result<(), String> {
        let light = Light::new(status.phase, bright);
        if light != self.light {
            self.icon
                .set_icon(Some(light.icon()?))
                .map_err(|error| error.to_string())?;
            self.light = light;
        }
        // An open menu keeps its items. The next pass brings the new ones.
        if self.shown.as_ref() == Some(&status) || paint::is_menu_open() {
            return Ok(());
        }
        let menu = menu::build(&status.rows()).map_err(|error| error.to_string())?;
        *self.commands.lock().unwrap() = menu.commands;
        let brush = paint::style(&self.icon, &menu.popup, &menu.looks);
        self.icon.set_menu(Some(Box::new(menu.popup)));
        self.brush = brush;
        self.icon
            .set_tooltip(Some(status.tooltip()))
            .map_err(|error| error.to_string())?;
        self.shown = Some(status);
        Ok(())
    }
}

fn listen(
    sender: Sender<Command>,
    commands: Commands,
    wake: impl Fn() + Clone + Send + Sync + 'static,
) {
    let refresh = wake.clone();
    let send = move |command| {
        let _ = sender.send(command);
        wake();
    };
    let click = send.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let commands = commands.lock().unwrap();
        if let Some((_, command)) = commands.iter().find(|(id, _)| *id == event.id) {
            send(*command);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |event| match event {
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => click(Command::Open),
        // Something may have changed behind an open menu.
        TrayIconEvent::Enter { .. } | TrayIconEvent::Leave { .. } => refresh(),
        _ => {}
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_light_is_a_valid_icon() {
        for light in [Light::Desktop, Light::Bright, Light::Dim, Light::Gaming] {
            light.icon().unwrap();
        }
    }

    #[test]
    fn the_light_blinks_only_while_a_mode_is_on_its_way() {
        for bright in [true, false] {
            assert_eq!(Light::new(Phase::Desktop, bright), Light::Desktop);
            assert_eq!(Light::new(Phase::Gaming, bright), Light::Gaming);
        }
        for phase in [Phase::Countdown(3), Phase::Activating, Phase::Restoring] {
            assert_eq!(Light::new(phase, true), Light::Bright);
            assert_eq!(Light::new(phase, false), Light::Dim);
        }
    }
}
