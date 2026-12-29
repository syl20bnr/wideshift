//! The two modes and the way between them.
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{
    audio::OutputDevice,
    beat::{COUNTDOWN, DROP},
    behavior,
    display::{self, Resolution},
    settings::{
        self, FeatureChoices, PendingResolution, Settings, activation_choices,
        pending_resolution_for_mode,
    },
    sound::{self, SoundCue},
    system::System,
};

/// The press shows for as long as the output takes to wake up.
const PRESS: Duration = Duration::from_millis(sound::WARM_UP_MILLISECONDS as u64);
/// How long the output may take to start before the countdown goes without it.
const PATIENCE: Duration = Duration::from_secs(1);
/// Differences in the start of the sound that nobody sees.
const JITTER: Duration = Duration::from_millis(4);
const BLINK: Duration = Duration::from_millis(500);
/// Time to play before the one invitation to sponsor WideShift.
const WEEK: u64 = 7 * 24 * 60 * 60;
/// The invitation lets the desktop settle and the sound fade first.
const APPLAUSE: Duration = Duration::from_millis(1800);
/// How long the volume has to rest before a sample plays, so that a drag does
/// not start it over and over.
const SETTLE: Duration = Duration::from_millis(200);

/// What the window and the tray show.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Desktop,
    EnterPressed,
    Countdown(u8),
    Activating,
    Gaming,
    RestorePressed,
    Restoring,
}

impl Phase {
    /// Whether the mode is on its way and cannot be switched again yet.
    pub fn is_busy(self) -> bool {
        !matches!(self, Self::Desktop | Self::Gaming)
    }

    pub fn is_gaming(self) -> bool {
        matches!(self, Self::Activating | Self::Gaming | Self::RestorePressed)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Step {
    Pressed,
    Countdown,
    /// Gaming Mode is active while the last beats animate.
    Drop,
    /// Shown once before Windows blocks the thread during restore.
    Restoring,
}

#[derive(Clone, Copy, Debug)]
struct Transition {
    step: Step,
    /// When the button was pressed.
    since: Instant,
    /// When the first digit shows.
    start: Instant,
    change_resolution: bool,
    cues: Cues,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cues {
    Silent,
    /// The countdown and the drop wait in the output, which sets the pace.
    Queued(Heard),
    /// The output keeps no time, so the drop has to be started.
    Separate,
}

/// When the sound started, by its last few positions.
///
/// A position only moves every 10 ms or so. The earliest start among them is
/// the one that was read right after a move.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Heard {
    last_position: Duration,
    starts: [Option<Instant>; 6],
    next: usize,
}

impl Heard {
    fn add(&mut self, start: Instant) -> Instant {
        self.starts[self.next % self.starts.len()] = Some(start);
        self.next += 1;
        self.starts.into_iter().flatten().fold(start, Instant::min)
    }
}

impl Transition {
    /// Moves the start of the countdown to when it is heard.
    fn follow(&mut self, position: Option<Duration>, now: Instant) {
        let (Cues::Queued(heard), Some(position)) = (&mut self.cues, position) else {
            return;
        };
        // A disconnected output can report a completed buffer immediately
        // or freeze partway through. Keep the last good start in either case.
        let elapsed = now.saturating_duration_since(self.since);
        if position > elapsed + JITTER || elapsed > position + PATIENCE {
            self.cues = Cues::Silent;
            return;
        }
        if position.is_zero() {
            // Not a sound yet.
            if heard.next == 0 && now - self.since < PATIENCE {
                self.start = now + PRESS;
            }
            return;
        }
        // A repeated or older reading gives no new timing information.
        if position <= heard.last_position {
            return;
        }
        heard.last_position = position;
        let start = heard.add(now + PRESS - position);
        let moved = start.max(self.start) - start.min(self.start);
        if moved > JITTER {
            self.start = start;
        }
    }
}

/// The gaming resolutions to choose from.
#[derive(Clone, Debug, Default)]
pub struct Resolutions {
    pub choices: Vec<Resolution>,
    pub available: Vec<Resolution>,
    pub native: Option<Resolution>,
}

pub struct Session {
    pub settings: Settings,
    pub resolutions: Resolutions,
    pub outputs: Vec<OutputDevice>,
    pub errors: Vec<String>,
    /// A resolution Windows refused, and why.
    pub retry: Option<(PendingResolution, String)>,
    /// Windows refused to restore something, so the actions can be edited.
    pub restore_failed: bool,
    transition: Option<Transition>,
    /// When to show the invitation to sponsor WideShift.
    invitation: Option<Instant>,
    /// When to play a sample of a new volume.
    sample: Option<Instant>,
    system: Box<dyn System>,
}

impl Session {
    pub fn new(settings: Settings, errors: Vec<String>, system: Box<dyn System>) -> Self {
        let mut session = Self {
            retry: settings.pending_resolution.map(saved_retry),
            settings,
            resolutions: Resolutions::default(),
            outputs: Vec::new(),
            errors,
            restore_failed: false,
            transition: None,
            invitation: None,
            sample: None,
            system,
        };
        let percent = &mut session.settings.window_transparency;
        *percent = (*percent).min(behavior::MAX_TRANSPARENCY_PERCENT);
        let volume = &mut session.settings.sound_volume;
        *volume = (*volume).min(100);
        session.system.set_volume(session.settings.sound_volume);
        session.refresh_devices();
        session
    }

    /// Reads the monitor and the sound outputs, which change with docks,
    /// headsets and Remote Desktop.
    pub fn refresh_devices(&mut self) {
        if let Err(error) = self.load_resolutions() {
            self.report(format!("Display modes are unavailable: {error}"));
        }
        match self.system.outputs() {
            Ok(outputs) => self.outputs = outputs,
            Err(error) => self.report(error),
        }
    }

    fn load_resolutions(&mut self) -> Result<(), String> {
        let displays = self.system.displays()?;
        let native = displays.native;
        let allowed = |r: &Resolution| native.is_none_or(|native| r.height <= native.height);
        let mut available = displays.available;
        available.extend([Some(displays.current), native].into_iter().flatten());
        available.retain(allowed);
        display::sort_resolutions_descending(&mut available);
        available.dedup();
        let default = [Some(displays.current), native, available.first().copied()]
            .into_iter()
            .flatten()
            .find(allowed)
            .ok_or_else(|| display::DisplayError::NoResolutions.to_string())?;

        // The first start captures the desktop resolution as the restore point.
        self.settings.desktop_resolution.get_or_insert(default);
        let gaming = self.settings.gaming_resolution.get_or_insert(default);
        if !allowed(gaming) {
            *gaming = default;
        }
        // Keep a profile of another monitor in sight instead of replacing it.
        let mut choices = available.clone();
        choices.push(*gaming);
        display::sort_resolutions_descending(&mut choices);
        choices.dedup();
        self.resolutions = Resolutions {
            choices,
            available,
            native,
        };
        Ok(())
    }

    pub fn phase(&self, now: Instant) -> Phase {
        let gaming = self.settings.gaming_mode_active;
        let Some(transition) = self.transition else {
            return if gaming {
                Phase::Gaming
            } else {
                Phase::Desktop
            };
        };
        match (gaming, transition.step) {
            (false, Step::Pressed) => Phase::EnterPressed,
            (_, Step::Countdown) => {
                let age = now.saturating_duration_since(transition.start);
                if age < COUNTDOWN {
                    Phase::Countdown(digit(age))
                } else {
                    Phase::Activating
                }
            }
            (_, Step::Drop) => Phase::Activating,
            (true, Step::Pressed) => Phase::RestorePressed,
            (_, Step::Restoring) => Phase::Restoring,
        }
    }

    /// When the countdown started, until its drop has landed.
    pub fn countdown_since(&self) -> Option<Instant> {
        self.transition
            .filter(|t| matches!(t.step, Step::Countdown | Step::Drop))
            .map(|t| t.start)
    }

    /// Whether the activating light of the tray is in its bright half.
    pub fn is_blink_bright(&self, now: Instant) -> bool {
        self.transition.is_none_or(|t| {
            let since = if t.step == Step::Pressed {
                t.since
            } else {
                t.start
            };
            let halves = now.saturating_duration_since(since).as_millis() / BLINK.as_millis();
            halves.is_multiple_of(2)
        })
    }

    /// Start towards the other mode. `change_resolution` can leave the
    /// resolution out of one activation.
    pub fn switch(&mut self, change_resolution: bool, now: Instant) {
        if self.transition.is_some() {
            return;
        }
        self.errors.clear();
        self.retry = None;
        self.invitation = None;
        self.sample = None;
        let cues = if !self.settings.sounds_enabled {
            Cues::Silent
        } else if self.settings.gaming_mode_active {
            self.system.warm_up();
            Cues::Silent
        } else if self.system.prepare_countdown() {
            Cues::Queued(Heard::default())
        } else {
            self.system.play(SoundCue::Countdown);
            Cues::Separate
        };
        self.transition = Some(Transition {
            step: Step::Pressed,
            since: now,
            start: now + PRESS,
            change_resolution,
            cues,
        });
    }

    /// Moves the transition along. The caller shows the new phase before it
    /// calls again.
    pub fn tick(&mut self, now: Instant) {
        if self.sample.is_some_and(|due| now >= due) {
            self.sample = None;
            self.system.play(SoundCue::GamingEnter);
        }
        let Some(transition) = &mut self.transition else {
            return;
        };
        let gaming = self.settings.gaming_mode_active;
        if !gaming {
            transition.follow(self.system.sound_position(), now);
        }
        let countdown = now.saturating_duration_since(transition.start);
        let change_resolution = transition.change_resolution;
        match transition.step {
            Step::Pressed if now >= transition.start => {
                transition.step = if gaming {
                    Step::Restoring
                } else {
                    Step::Countdown
                };
            }
            Step::Countdown if countdown >= COUNTDOWN => {
                if transition.cues == Cues::Separate {
                    self.system.play(SoundCue::GamingEnter);
                }
                transition.step = Step::Drop;
                self.apply(change_resolution);
                if !self.settings.gaming_mode_active || countdown >= COUNTDOWN + DROP {
                    self.transition = None;
                }
            }
            Step::Drop if countdown >= COUNTDOWN + DROP => self.transition = None,
            Step::Restoring => {
                self.transition = None;
                self.apply(change_resolution);
            }
            _ => {}
        }
    }

    pub fn is_switching(&self) -> bool {
        self.transition.is_some()
    }

    fn apply(&mut self, change_resolution: bool) {
        let was_gaming = self.settings.gaming_mode_active;
        if was_gaming {
            self.restore();
        } else {
            self.activate(change_resolution);
        }
        if self.settings.sounds_enabled {
            match (was_gaming, self.settings.gaming_mode_active) {
                (true, false) => self.system.play(SoundCue::GamingLeave),
                // The drop came too early.
                (false, false) => self.system.silence(),
                _ => {}
            }
        }
        self.save("Could not update the persistent mode state");
        if was_gaming && !self.settings.gaming_mode_active {
            self.plan_invitation(SystemTime::now(), Instant::now());
        }
    }

    pub fn remember_first_use(&mut self, today: SystemTime) {
        if self.settings.first_used.is_none() {
            self.settings.first_used = Some(seconds(today));
            // Without it the week starts next time.
            let _ = self.system.save(&self.settings);
        }
    }

    /// Asks for support once, on the first way back to the desktop after a
    /// week, and never beside a problem.
    fn plan_invitation(&mut self, today: SystemTime, now: Instant) {
        let settings = &self.settings;
        let week = |start| seconds(today).saturating_sub(start) >= WEEK;
        let fine = self.errors.is_empty() && self.retry.is_none();
        if fine && !settings.invited && settings.first_used.is_some_and(week) {
            self.invitation = Some(now + APPLAUSE);
        }
    }

    /// Whether something is due soon, for which passes have to keep coming.
    pub fn is_waiting(&self) -> bool {
        self.is_switching() || self.invitation.is_some() || self.sample.is_some()
    }

    /// Whether to show the invitation now.
    pub fn take_invitation(&mut self, now: Instant) -> bool {
        if self.invitation.is_none_or(|due| now < due) {
            return false;
        }
        self.invitation = None;
        self.settings.invited = true;
        // Never ask without a note of it, or it would ask again.
        let saved = self.system.save(&self.settings).is_ok();
        self.settings.invited = saved;
        saved
    }

    fn activate(&mut self, change_resolution: bool) {
        let before = self.settings.clone();
        let choices = activation_choices(&self.settings.features, change_resolution);
        let mut output = None;
        self.settings.output_before_activation = None;
        if choices.change_output_device {
            let Some(id) = self.settings.gaming_output_device_id.clone() else {
                self.settings = before;
                return self.report("Choose a Gaming Mode output device first.".into());
            };
            match self.system.output_snapshot() {
                Ok(snapshot) => self.settings.output_before_activation = Some(snapshot),
                Err(error) => {
                    self.settings = before;
                    return self.report(error);
                }
            }
            output = Some(id);
        }
        self.settings.gaming_mode_active = true;
        self.settings.active_mode_features = Some(choices.clone());
        self.settings.taskbar_auto_hide_before_activation = choices
            .taskbar_auto_hide
            .then(|| self.system.taskbar_auto_hide());
        self.settings.pending_resolution = pending_resolution_for_mode(
            true,
            choices.change_resolution,
            self.settings.gaming_resolution,
        );

        // Commit a recovery record before changing Windows. A crash at any
        // later point can then be repaired or retried.
        if let Err(error) = self.system.save(&self.settings) {
            self.settings = before;
            return self.report(format!(
                "Gaming Mode was not activated because its recovery state could not be saved: {error}"
            ));
        }

        self.errors = self.system.activate(choices.toggle_options());
        if let Some(id) = output
            && let Err(error) = self.system.select_output(&id)
        {
            self.report(error);
        }
        self.restore_failed = false;
        self.apply_pending_resolution();
    }

    fn restore(&mut self) {
        let before = self.settings.clone();
        let choices = before
            .active_mode_features
            .clone()
            .unwrap_or_else(|| before.features.clone());
        self.errors = self.system.restore(
            choices.toggle_options(),
            before.taskbar_auto_hide_before_activation,
        );
        if choices.change_output_device {
            let result = match &before.output_before_activation {
                Some(snapshot) => self.system.restore_output(snapshot),
                None => Err("Audio output: The original output device is unavailable.".into()),
            };
            if let Err(error) = result {
                self.report(error);
            }
        }
        self.restore_failed = !self.errors.is_empty();
        if self.restore_failed {
            self.settings.active_mode_features = Some(choices);
            self.report(
                "Turn off a failing action if Windows cannot restore it, then retry.".into(),
            );
            self.retry = self.settings.pending_resolution.map(saved_retry);
            return;
        }

        self.settings.gaming_mode_active = false;
        self.settings.active_mode_features = None;
        self.settings.taskbar_auto_hide_before_activation = None;
        self.settings.output_before_activation = None;
        self.settings.pending_resolution = pending_resolution_for_mode(
            false,
            choices.change_resolution,
            self.settings.desktop_resolution,
        );
        // Windows is restored, but the app stays in Gaming Mode until the
        // desktop state is safely on disk.
        if let Err(error) = self.system.save(&self.settings) {
            self.settings = before;
            self.settings.active_mode_features = Some(choices);
            self.restore_failed = true;
            return self.report(format!(
                "Windows was restored, but Desktop Mode could not be saved. Retry the restore: {error}"
            ));
        }
        self.apply_pending_resolution();
    }

    fn apply_pending_resolution(&mut self) {
        let Some(pending) = self.settings.pending_resolution else {
            return;
        };
        match self.system.set_resolution(pending.target) {
            Ok(()) => {
                self.settings.pending_resolution = None;
                self.retry = None;
            }
            Err(error) => self.retry = Some((pending, error)),
        }
    }

    pub fn retry_resolution(&mut self) {
        self.apply_pending_resolution();
        self.save("Could not save the resolution change");
    }

    /// Whether the actions can be edited: not while they are in use, unless
    /// one of them stands in the way of a restore.
    pub fn is_editable(&self) -> bool {
        !self.is_switching() && (!self.settings.gaming_mode_active || self.restore_failed)
    }

    pub fn edit_features(&mut self, edit: impl FnOnce(&mut FeatureChoices)) {
        if !self.is_editable() {
            return;
        }
        edit(&mut self.settings.features);
        if self.settings.gaming_mode_active {
            self.settings.active_mode_features = Some(self.settings.features.clone());
        }
        self.save("Could not save your loadout");
    }

    pub fn set_gaming_resolution(&mut self, resolution: Resolution) {
        self.errors.clear();
        self.settings.gaming_resolution = Some(resolution);
        if settings::cancel_pending_gaming_resolution(&mut self.settings.pending_resolution) {
            self.retry = None;
        }
        self.save("Could not save the gaming resolution");
    }

    pub fn set_gaming_output(&mut self, id: String) {
        self.errors.clear();
        self.settings.gaming_output_device_id = Some(id);
        self.save("Could not save the gaming audio output");
    }

    pub fn set_login(&mut self, enabled: bool, minimized: bool) {
        self.errors.clear();
        if (enabled || self.settings.startup_at_login)
            && let Err(error) = self.system.set_login(enabled, minimized)
        {
            return self.report(error);
        }
        self.settings.startup_at_login = enabled;
        self.settings.startup_minimized = minimized;
        self.save("Could not save the startup options");
    }

    pub fn set_sounds(&mut self, enabled: bool) {
        self.settings.sounds_enabled = enabled;
        self.sample = None;
        self.save("Could not save the sound option");
        if enabled {
            self.system.play(SoundCue::GamingEnter);
        }
    }

    pub fn set_volume(&mut self, percent: u8, now: Instant) {
        self.settings.sound_volume = percent.min(100);
        self.system.set_volume(self.settings.sound_volume);
        self.save("Could not save the volume");
        // A sample, but not over the way into the other mode.
        if self.settings.sounds_enabled && !self.is_switching() {
            self.sample = Some(now + SETTLE);
        }
    }

    pub fn set_transparency(&mut self, percent: u8) {
        self.settings.window_transparency = percent.min(behavior::MAX_TRANSPARENCY_PERCENT);
        self.apply_transparency();
        self.save("Could not save the transparency");
    }

    /// Showing the window resets its style, so this also runs after that.
    pub fn apply_transparency(&mut self) {
        let result = self
            .system
            .set_transparency(self.settings.window_transparency);
        if let Err(error) = result {
            self.report(error);
        }
    }

    pub fn acknowledge_tray(&mut self) {
        self.settings.tray_close_notice_acknowledged = true;
        self.save("Could not save your choice");
    }

    fn save(&mut self, problem: &str) {
        if let Err(error) = self.system.save(&self.settings) {
            self.report(format!("{problem}: {error}"));
        }
    }

    pub fn report(&mut self, error: String) {
        if !self.errors.contains(&error) {
            self.errors.push(error);
        }
    }
}

fn saved_retry(pending: PendingResolution) -> (PendingResolution, String) {
    let target = pending.target;
    let reason = format!("The saved resolution change to {target} still needs to be retried.");
    (pending, reason)
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

fn digit(age: Duration) -> u8 {
    3 - age.as_secs().min(2) as u8
}

#[cfg(test)]
mod tests;
