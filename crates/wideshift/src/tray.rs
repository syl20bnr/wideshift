//! The icon and menu in the notification area.
use std::sync::mpsc::{self, Receiver, Sender};

use tray_icon::{
    Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{ContextMenu as _, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows::Win32::UI::WindowsAndMessaging::{HMENU, SetMenuDefaultItem};

use crate::session::Phase;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    Open,
    Switch,
    SwitchWithoutResolution,
    Quit,
}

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
    switch: MenuItem,
    switch_without_resolution: MenuItem,
    shown: Option<(Phase, Light)>,
}

impl Tray {
    /// Builds the icon on the thread of the window. `wake` runs after each
    /// command.
    pub fn new(
        wake: impl Fn() + Clone + Send + Sync + 'static,
    ) -> Result<(Self, Sender<Command>, Receiver<Command>), String> {
        let (sender, receiver) = mpsc::channel();
        let (icon, switch, switch_without_resolution) =
            build(sender.clone(), wake).map_err(|error| error.to_string())?;
        let tray = Self {
            icon,
            switch,
            switch_without_resolution,
            shown: None,
        };
        Ok((tray, sender, receiver))
    }

    pub fn show(&mut self, phase: Phase, bright: bool) -> Result<(), String> {
        let light = Light::new(phase, bright);
        let shown = self.shown.replace((phase, light));
        if shown.is_none_or(|(before, _)| before != phase) {
            self.switch.set_text(label(phase));
            self.switch.set_enabled(!phase.is_busy());
            self.switch_without_resolution
                .set_enabled(phase == Phase::Desktop);
        }
        if shown.is_none_or(|(_, before)| before != light) {
            let icon = light.icon()?;
            self.icon
                .set_icon(Some(icon))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

type Built = (TrayIcon, MenuItem, MenuItem);

fn build(
    commands: Sender<Command>,
    wake: impl Fn() + Clone + Send + Sync + 'static,
) -> Result<Built, Box<dyn std::error::Error>> {
    let item = |text: &str| MenuItem::new(text, true, None);
    let open = item("Open WideShift");
    let switch = item(&label(Phase::Desktop));
    let without_resolution = item("Enter Gaming Mode, keep resolution");
    let quit = item("Quit");
    let menu = Menu::new();
    menu.append_items(&[
        &open,
        &PredefinedMenuItem::separator(),
        &switch,
        &without_resolution,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;
    // Windows shows the action of a double click in bold.
    unsafe { SetMenuDefaultItem(HMENU(menu.hpopupmenu() as *mut _), 0, 1) }?;

    let icon = TrayIconBuilder::new()
        .with_tooltip(crate::NAME)
        .with_icon(Light::Desktop.icon()?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .build()?;

    let ids = [
        (open.id().clone(), Command::Open),
        (switch.id().clone(), Command::Switch),
        (
            without_resolution.id().clone(),
            Command::SwitchWithoutResolution,
        ),
        (quit.id().clone(), Command::Quit),
    ];
    let send = move |command| {
        let _ = commands.send(command);
        wake();
    };
    let click = send.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if let Some((_, command)) = ids.iter().find(|(id, _)| *id == event.id) {
            send(*command);
        }
    }));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = event
        {
            click(Command::Open);
        }
    }));
    Ok((icon, switch, without_resolution))
}

fn label(phase: Phase) -> String {
    match phase {
        Phase::Desktop | Phase::EnterPressed => "Enter Gaming Mode".into(),
        Phase::Countdown(digit) => format!("Entering in {digit}…"),
        Phase::Activating => "Entering…".into(),
        Phase::Gaming | Phase::RestorePressed => "Return to Desktop Mode".into(),
        Phase::Restoring => "Returning…".into(),
    }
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
