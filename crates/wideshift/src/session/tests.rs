use super::*;
use crate::demo::Demo;

const NATIVE: Resolution = Resolution::new(3440, 1440);
const GAMING: Resolution = Resolution::new(2560, 1440);

fn session(settings: Settings) -> (Session, Demo) {
    let demo = Demo::default();
    let session = Session::new(settings, Vec::new(), Box::new(demo.clone()));
    (session, demo)
}

fn ready() -> (Session, Demo) {
    session(Settings {
        gaming_resolution: Some(GAMING),
        ..Settings::default()
    })
}

/// Switches, and returns what the system was asked for.
fn switch(session: &mut Session, demo: &Demo) -> Vec<String> {
    demo.0.borrow_mut().calls.clear();
    let start = Instant::now();
    session.switch(true, start);
    let mut passes = 0;
    while session.is_switching() {
        passes += 1;
        assert!(passes < 10);
        session.tick(start + PRESS + COUNTDOWN + DROP);
    }
    std::mem::take(&mut demo.0.borrow_mut().calls)
}

#[test]
fn a_round_trip_changes_and_restores_everything_in_order() {
    let (mut session, demo) = ready();
    assert_eq!(session.settings.desktop_resolution, Some(NATIVE));
    session.edit_features(|f| f.change_output_device = true);
    session.set_gaming_output("headset".into());
    assert_eq!(
        switch(&mut session, &demo),
        [
            "countdown",
            "snapshot",
            "save gaming",
            "activate",
            "output headset",
            "resolution 2560 × 1440",
            "save gaming",
        ]
    );
    assert!(session.settings.gaming_mode_active && session.errors.is_empty());
    assert_eq!(
        switch(&mut session, &demo),
        [
            "warm-up",
            "restore Some(true)",
            "output-back",
            "save desktop",
            "resolution 3440 × 1440",
            "play GamingLeave",
            "save desktop",
        ]
    );
    assert!(!session.settings.gaming_mode_active && session.errors.is_empty());
}

#[test]
fn setup_starts_on_the_first_hit_and_the_animation_finishes_on_the_last() {
    let (mut session, demo) = ready();
    let start = Instant::now();
    let at = |ms| start + PRESS + Duration::from_millis(ms);
    session.switch(true, start);
    session.switch(true, start);
    assert_eq!(session.phase(start), Phase::EnterPressed);
    session.tick(start + PRESS / 2);
    assert_eq!(session.phase(start), Phase::EnterPressed);
    // A late pass does not delay the digits.
    session.tick(at(40));
    for (ms, digit) in [(40, 3), (999, 3), (1000, 2), (2000, 1), (2999, 1)] {
        session.tick(at(ms));
        assert_eq!(session.phase(at(ms)), Phase::Countdown(digit));
    }
    assert!(session.is_blink_bright(at(1100)) && !session.is_blink_bright(at(600)));
    let activations = || {
        demo.0
            .borrow()
            .calls
            .iter()
            .filter(|c| *c == "activate")
            .count()
    };
    assert_eq!(activations(), 0);
    for ms in [3000, 3500, 3999] {
        session.tick(at(ms));
        assert_eq!(activations(), 1);
        assert_eq!(session.phase(at(ms)), Phase::Activating);
        assert!(session.phase(at(ms)).is_gaming());
        assert_eq!(session.countdown_since(), Some(at(0)));
    }
    session.tick(at(4000));
    assert_eq!(session.phase(at(4000)), Phase::Gaming);
    assert_eq!(activations(), 1);
}

#[test]
fn the_digits_wait_for_the_sound_and_stay_with_it() {
    let (mut session, demo) = ready();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let hear = |session: &mut Session, ms, played| {
        demo.0.borrow_mut().position = Some(Duration::from_millis(played));
        session.tick(at(ms));
        session.phase(at(ms))
    };
    session.switch(true, start);
    // The output takes 300 ms to start.
    assert_eq!(hear(&mut session, 300, 0), Phase::EnterPressed);
    assert_eq!(hear(&mut session, 459, 159), Phase::EnterPressed);
    assert_eq!(hear(&mut session, 460, 160), Phase::Countdown(3));
    // A position that lags behind a little does not move the digits.
    assert_eq!(hear(&mut session, 1460, 1150), Phase::Countdown(2));
    assert_eq!(session.countdown_since(), Some(at(460)));
    // A stall does, once it shows in every position.
    for ms in (1500..2460).step_by(20) {
        hear(&mut session, ms, ms - 400);
    }
    assert_eq!(session.countdown_since(), Some(at(560)));
    assert_eq!(hear(&mut session, 2559, 2159), Phase::Countdown(2));
    assert_eq!(hear(&mut session, 2560, 2160), Phase::Countdown(1));
    assert_eq!(hear(&mut session, 3559, 3159), Phase::Countdown(1));
    assert!(!session.settings.gaming_mode_active);
    assert_eq!(hear(&mut session, 3560, 3160), Phase::Activating);
    assert!(session.settings.gaming_mode_active);
}

#[test]
fn an_output_that_never_starts_does_not_hold_the_countdown() {
    let (mut session, demo) = ready();
    demo.0.borrow_mut().position = Some(Duration::ZERO);
    let start = Instant::now();
    session.switch(true, start);
    for ms in (0..3000).step_by(20) {
        session.tick(start + Duration::from_millis(ms));
    }
    let phase = session.phase(start + Duration::from_millis(3000));
    assert_eq!(phase, Phase::Countdown(2));
}

#[test]
fn an_output_returning_the_whole_buffer_cannot_skip_the_digits() {
    let (mut session, demo) = ready();
    let start = Instant::now();
    session.switch(true, start);
    demo.0.borrow_mut().position = Some(Duration::from_millis(5560));
    for (second, digit) in [(0, 3), (1, 2), (2, 1)] {
        let now = start + PRESS + Duration::from_secs(second);
        session.tick(now);
        assert_eq!(session.phase(now), Phase::Countdown(digit));
    }
}

#[test]
fn a_frozen_playback_position_cannot_hold_the_transition_forever() {
    let (mut session, demo) = ready();
    let start = Instant::now();
    session.switch(true, start);
    demo.0.borrow_mut().position = Some(PRESS);
    for ms in (160..4220).step_by(20) {
        session.tick(start + Duration::from_millis(ms));
    }
    assert_eq!(session.phase(start + Duration::from_secs(6)), Phase::Gaming);
}

#[test]
fn a_failed_activation_cuts_the_drop() {
    let (mut session, demo) = ready();
    demo.0.borrow_mut().failing = vec!["save"];
    let start = Instant::now();
    session.switch(true, start);
    session.tick(start + PRESS);
    session.tick(start + PRESS + COUNTDOWN);
    assert!(!session.is_switching());
    assert!(demo.0.borrow().calls.contains(&"silence".into()));
}

#[test]
fn the_drop_still_plays_without_a_prepared_output() {
    let (mut session, demo) = ready();
    demo.0.borrow_mut().failing = vec!["countdown"];
    let start = Instant::now();
    session.switch(true, start);
    session.tick(start + PRESS);
    session.tick(start + PRESS + COUNTDOWN);
    assert!(session.settings.gaming_mode_active);
    session.tick(start + PRESS + COUNTDOWN + DROP);
    let calls = &demo.0.borrow().calls;
    let play: Vec<_> = calls.iter().filter(|c| c.starts_with("play")).collect();
    assert_eq!(play, ["play Countdown", "play GamingEnter"]);
}

#[test]
fn nothing_changes_without_a_recovery_record() {
    let (mut session, demo) = ready();
    demo.0.borrow_mut().failing = vec!["save"];
    let calls = switch(&mut session, &demo);
    assert!(!calls.iter().any(|c| c == "activate"), "{calls:?}");
    assert!(!session.settings.gaming_mode_active);
    assert!(session.errors[0].contains("was not activated"));
}

#[test]
fn a_failing_restore_stays_in_gaming_mode_until_its_action_is_off() {
    let (mut session, demo) = ready();
    switch(&mut session, &demo);
    assert!(!session.is_editable());
    demo.0.borrow_mut().failing = vec!["restore"];
    switch(&mut session, &demo);
    assert!(session.settings.gaming_mode_active && session.restore_failed);
    assert!(session.is_editable());

    session.edit_features(|f| f.desktop_icons = false);
    let active = session.settings.active_mode_features.as_ref().unwrap();
    assert!(!active.desktop_icons);
    demo.0.borrow_mut().failing.clear();
    switch(&mut session, &demo);
    assert!(!session.settings.gaming_mode_active && session.errors.is_empty());
}

#[test]
fn a_refused_resolution_can_be_retried() {
    let (mut session, demo) = ready();
    demo.0.borrow_mut().failing = vec!["resolution"];
    switch(&mut session, &demo);
    assert!(session.settings.gaming_mode_active);
    assert_eq!(session.retry.as_ref().unwrap().0.target, GAMING);
    demo.0.borrow_mut().failing.clear();
    session.retry_resolution();
    assert!(session.retry.is_none() && session.settings.pending_resolution.is_none());
}

#[test]
fn gaming_mode_needs_an_output_only_when_it_switches_the_output() {
    let (mut session, demo) = ready();
    session.edit_features(|f| f.change_output_device = true);
    switch(&mut session, &demo);
    assert!(!session.settings.gaming_mode_active);
    assert_eq!(
        session.errors,
        ["Choose a Gaming Mode output device first."]
    );
}

#[test]
fn one_activation_can_keep_the_resolution() {
    let (mut session, demo) = ready();
    let start = Instant::now();
    session.switch(false, start);
    for _ in 0..3 {
        session.tick(start + PRESS + COUNTDOWN + DROP);
    }
    assert!(session.settings.gaming_mode_active);
    let calls = &demo.0.borrow().calls;
    assert!(!calls.iter().any(|c| c.starts_with("resolution")));
}

#[test]
fn resolutions_fit_the_monitor_and_keep_the_profile_of_another_one() {
    let tall = Resolution::new(2560, 1600);
    let (shift, _) = session(Settings {
        gaming_resolution: Some(tall),
        ..Settings::default()
    });
    assert_eq!(shift.settings.gaming_resolution, Some(NATIVE));

    let wide = Resolution::new(5120, 1440);
    let (shift, _) = session(Settings {
        gaming_resolution: Some(wide),
        ..Settings::default()
    });
    assert_eq!(shift.settings.gaming_resolution, Some(wide));
    assert!(shift.resolutions.choices.contains(&wide));
    assert!(!shift.resolutions.available.contains(&wide));
}

#[test]
fn a_silent_app_never_touches_the_sound_output() {
    let (mut session, demo) = ready();
    session.set_sounds(false);
    let calls = switch(&mut session, &demo);
    assert!(
        !calls
            .iter()
            .any(|c| c.starts_with("play") || c == "countdown")
    );
}

#[test]
fn a_new_volume_plays_one_sample_once_it_rests() {
    let (mut session, demo) = session(Settings {
        sound_volume: 250,
        ..Settings::default()
    });
    assert_eq!(demo.0.borrow().calls[0], "volume 100");
    demo.0.borrow_mut().calls.clear();
    let now = Instant::now();
    session.set_volume(60, now);
    session.set_volume(40, now + SETTLE / 2);
    session.tick(now + SETTLE);
    let mut calls = vec!["volume 60", "save desktop", "volume 40", "save desktop"];
    assert_eq!(demo.0.borrow().calls, calls);
    session.tick(now + SETTLE * 2);
    session.tick(now + SETTLE * 3);
    calls.push("play GamingEnter");
    assert_eq!(demo.0.borrow().calls, calls);
    assert_eq!(session.settings.sound_volume, 40);

    // Not over the way into the other mode.
    session.switch(true, now);
    session.set_volume(60, now);
    assert!(session.sample.is_none());
}

#[test]
fn it_asks_for_support_once_after_a_week() {
    let (mut session, _) = session(Settings::default());
    let start = SystemTime::now();
    let day = |day: u64| start + Duration::from_secs(day * 24 * 60 * 60);
    let now = Instant::now();
    session.plan_invitation(day(9), now);
    assert!(!session.is_waiting());
    session.remember_first_use(day(0));
    session.remember_first_use(day(5));
    session.plan_invitation(day(6), now);
    assert!(!session.is_waiting());

    // Not beside a problem, and not over the next match.
    session.report("Something failed.".into());
    session.plan_invitation(day(8), now);
    assert!(!session.is_waiting());
    session.errors.clear();
    session.plan_invitation(day(8), now);
    assert!(session.is_waiting());
    session.switch(true, now);
    assert!(!session.take_invitation(now + APPLAUSE));
    assert!(!session.settings.invited);

    session.plan_invitation(day(8), now);
    assert!(!session.take_invitation(now));
    assert!(session.take_invitation(now + APPLAUSE));
    assert!(session.settings.invited);
    session.plan_invitation(day(9), now);
    assert!(session.invitation.is_none());
}
