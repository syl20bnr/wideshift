//! Everything a mode changes outside the app. The session talks to a trait, so
//! tests and scenes run without touching the desktop.
use std::{cell::RefCell, time::Duration};

use crate::{
    app::{self, ToggleOptions},
    audio::{self, OutputDevice, OutputSnapshot},
    behavior,
    display::{self, ChangeOutcome, Resolution},
    settings::{Settings, Store},
    sound::{SoundCue, SoundPlayer},
};

/// The modes of the primary monitor.
#[derive(Clone, Debug)]
pub struct Displays {
    pub available: Vec<Resolution>,
    pub current: Resolution,
    pub native: Option<Resolution>,
}

pub trait System {
    /// Applies the selected actions and returns what went wrong.
    fn activate(&self, options: ToggleOptions) -> Vec<String>;
    fn restore(&self, options: ToggleOptions, taskbar_auto_hide: Option<bool>) -> Vec<String>;
    fn taskbar_auto_hide(&self) -> bool;
    fn displays(&self) -> Result<Displays, String>;
    fn set_resolution(&self, resolution: Resolution) -> Result<(), String>;
    fn outputs(&self) -> Result<Vec<OutputDevice>, String>;
    fn output_snapshot(&self) -> Result<OutputSnapshot, String>;
    fn select_output(&self, id: &str) -> Result<(), String>;
    fn restore_output(&self, snapshot: &OutputSnapshot) -> Result<(), String>;
    fn save(&self, settings: &Settings) -> Result<(), String>;
    fn set_login(&self, enabled: bool, minimized: bool) -> Result<(), String>;
    fn set_transparency(&self, percent: u8) -> Result<(), String>;
    /// Queues the countdown behind a short silence that wakes the output up.
    fn prepare_countdown(&self) -> bool;
    /// How much sound has played since the countdown was prepared.
    fn sound_position(&self) -> Option<Duration>;
    fn silence(&self);
    fn warm_up(&self);
    /// How loud the next sounds are, in percent.
    fn set_volume(&self, percent: u8);
    fn play(&self, cue: SoundCue);
}

pub struct Windows {
    store: Store,
    player: RefCell<SoundPlayer>,
}

impl Windows {
    pub fn new(store: Store) -> Self {
        Self {
            store,
            player: RefCell::default(),
        }
    }
}

impl System for Windows {
    fn activate(&self, options: ToggleOptions) -> Vec<String> {
        app::activate(options).errors
    }

    fn restore(&self, options: ToggleOptions, taskbar_auto_hide: Option<bool>) -> Vec<String> {
        app::restore(options, taskbar_auto_hide).errors
    }

    fn taskbar_auto_hide(&self) -> bool {
        app::taskbar_auto_hide_enabled()
    }

    fn displays(&self) -> Result<Displays, String> {
        let text = |error: display::DisplayError| error.to_string();
        Ok(Displays {
            available: display::primary_resolutions().map_err(text)?,
            current: display::primary_resolution().map_err(text)?,
            native: display::primary_native_resolution().ok(),
        })
    }

    fn set_resolution(&self, target: Resolution) -> Result<(), String> {
        let current = display::primary_resolution()
            .map_err(|error| format!("Could not read the current resolution: {error}"))?;
        if current == target {
            return Ok(());
        }
        match display::set_primary_resolution(target) {
            Ok(ChangeOutcome::Applied) => {
                let applied = display::primary_resolution()
                    .map_err(|error| format!("Could not verify {target}: {error}"))?;
                if applied == target {
                    Ok(())
                } else {
                    Err(format!(
                        "Windows kept the primary monitor at {applied} instead of {target}."
                    ))
                }
            }
            Ok(ChangeOutcome::RestartRequired) => Err(format!(
                "Windows accepted {target}, but a restart is required before it can be used."
            )),
            Err(error) => Err(format!("Could not apply {target}: {error}")),
        }
    }

    fn outputs(&self) -> Result<Vec<OutputDevice>, String> {
        audio::output_devices()
    }

    fn output_snapshot(&self) -> Result<OutputSnapshot, String> {
        audio::default_output_snapshot()
    }

    fn select_output(&self, id: &str) -> Result<(), String> {
        audio::select_output(id)
    }

    fn restore_output(&self, snapshot: &OutputSnapshot) -> Result<(), String> {
        audio::restore_output(snapshot)
    }

    fn save(&self, settings: &Settings) -> Result<(), String> {
        self.store.save(settings)
    }

    fn set_login(&self, enabled: bool, minimized: bool) -> Result<(), String> {
        behavior::set_startup_at_login(enabled, minimized)
    }

    fn set_transparency(&self, percent: u8) -> Result<(), String> {
        let window =
            behavior::app_window().ok_or("Could not access the native window for transparency.")?;
        behavior::set_window_transparency(window, percent)
    }

    fn prepare_countdown(&self) -> bool {
        self.player.borrow_mut().prepare_countdown()
    }

    fn sound_position(&self) -> Option<Duration> {
        self.player.borrow().position()
    }

    fn silence(&self) {
        self.player.borrow_mut().silence();
    }

    fn warm_up(&self) {
        self.player.borrow_mut().warm_up();
    }

    fn set_volume(&self, percent: u8) {
        self.player.borrow_mut().set_volume(percent);
    }

    fn play(&self, cue: SoundCue) {
        self.player.borrow_mut().play(cue);
    }
}
