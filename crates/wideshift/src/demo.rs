//! A system that changes nothing, for scenes and tests.
use std::{cell::RefCell, rc::Rc, time::Duration};

use crate::{
    app::ToggleOptions,
    audio::{OutputDevice, OutputSnapshot},
    display::Resolution,
    settings::Settings,
    sound::SoundCue,
    system::{Displays, System},
};

/// What the session asked for, in order.
#[derive(Default)]
pub struct Log {
    pub calls: Vec<String>,
    /// Calls that fail, by their name.
    pub failing: Vec<&'static str>,
    /// How much sound has played, or none without a sound output.
    pub position: Option<Duration>,
}

#[derive(Clone, Default)]
pub struct Demo(pub Rc<RefCell<Log>>);

impl Demo {
    fn call(&self, name: &'static str, detail: impl std::fmt::Display) -> Result<(), String> {
        let mut log = self.0.borrow_mut();
        log.calls.push(format!("{name} {detail}").trim().to_owned());
        if log.failing.contains(&name) {
            Err(format!("{name} failed"))
        } else {
            Ok(())
        }
    }
}

impl System for Demo {
    fn activate(&self, _: ToggleOptions) -> Vec<String> {
        self.call("activate", "").err().into_iter().collect()
    }

    fn restore(&self, _: ToggleOptions, taskbar_auto_hide: Option<bool>) -> Vec<String> {
        let result = self.call("restore", format!("{taskbar_auto_hide:?}"));
        result.err().into_iter().collect()
    }

    fn taskbar_auto_hide(&self) -> bool {
        true
    }

    fn displays(&self) -> Result<Displays, String> {
        let native = Resolution::new(3440, 1440);
        let sizes = [(3440, 1440), (2560, 1440), (2560, 1080), (1920, 1080)];
        Ok(Displays {
            available: sizes.map(|(w, h)| Resolution::new(w, h)).into(),
            current: native,
            native: Some(native),
        })
    }

    fn set_resolution(&self, resolution: Resolution) -> Result<(), String> {
        self.call("resolution", resolution)
    }

    fn outputs(&self) -> Result<Vec<OutputDevice>, String> {
        let device = |id: &str, name: &str| OutputDevice {
            id: id.into(),
            name: name.into(),
        };
        Ok(vec![
            device("speakers", "Desk speakers"),
            device("headset", "Wireless headset"),
        ])
    }

    fn output_snapshot(&self) -> Result<OutputSnapshot, String> {
        self.call("snapshot", "")?;
        Ok(OutputSnapshot::default())
    }

    fn select_output(&self, id: &str) -> Result<(), String> {
        self.call("output", id)
    }

    fn restore_output(&self, _: &OutputSnapshot) -> Result<(), String> {
        self.call("output-back", "")
    }

    fn save(&self, settings: &Settings) -> Result<(), String> {
        let mode = if settings.gaming_mode_active {
            "gaming"
        } else {
            "desktop"
        };
        self.call("save", mode)
    }

    fn set_login(&self, enabled: bool, minimized: bool) -> Result<(), String> {
        self.call("login", format!("{enabled} {minimized}"))
    }

    fn set_transparency(&self, percent: u8) -> Result<(), String> {
        self.call("transparency", percent)
    }

    fn prepare_countdown(&self) -> bool {
        self.call("countdown", "").is_ok()
    }

    fn sound_position(&self) -> Option<Duration> {
        self.0.borrow().position
    }

    fn silence(&self) {
        let _ = self.call("silence", "");
    }

    fn warm_up(&self) {
        let _ = self.call("warm-up", "");
    }

    fn set_volume(&self, percent: u8) {
        let _ = self.call("volume", percent);
    }

    fn play(&self, cue: SoundCue) {
        let _ = self.call("play", format!("{cue:?}"));
    }
}
