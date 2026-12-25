use super::*;
use crate::{demo::Demo, settings::Settings};

fn app() -> (App, Demo) {
    let demo = Demo::default();
    let session = Session::new(Settings::default(), Vec::new(), Box::new(demo.clone()));
    (App::new(session, Updates::idle()), demo)
}

fn poll(app: &mut App) -> (EventFlow, Vec<WindowRequest>) {
    let mut requests = Vec::new();
    let flow = app.window(&WindowEvent::Focused, &mut requests);
    (flow, requests)
}

#[test]
fn closing_hides_only_after_the_tray_notice() {
    let (mut app, _) = app();
    assert!(app.asks_before_closing());
    app.update(Message::CloseWindow);
    assert_eq!(app.page, Page::TrayNotice);
    app.update(Message::AcceptTray);
    assert_eq!(app.page, Page::Main);
    assert!(!app.asks_before_closing());
    assert_eq!(app.respond(DesktopEvent::Poll), WindowAction::Hide);
    assert_eq!(app.respond(DesktopEvent::Poll), WindowAction::Default);
    assert_eq!(
        app.respond(DesktopEvent::CloseRequested),
        WindowAction::Hide
    );
}

#[test]
fn the_tray_opens_the_window_and_quits() {
    let (mut app, _) = app();
    app.command(Command::Open);
    assert_eq!(app.respond(DesktopEvent::Poll), WindowAction::Show);
    assert!(poll(&mut app).1.is_empty());
    app.command(Command::Quit);
    assert!(matches!(poll(&mut app).1[..], [WindowRequest::Close]));
}

#[test]
fn the_view_updates_when_the_phase_does() {
    let (mut app, _) = app();
    poll(&mut app);
    assert!(matches!(poll(&mut app).0, EventFlow::Ignored));
    app.update(Message::Switch);
    assert!(matches!(poll(&mut app).0, EventFlow::Consumed));
}

#[test]
fn a_tile_toggles_one_feature() {
    let (mut app, _) = app();
    let before = app.session.settings.features.clone();
    app.update(Message::Feature(Feature::Windows));
    let after = &app.session.settings.features;
    assert_ne!(after.minimize_all_windows, before.minimize_all_windows);
    assert_eq!(after.taskbar_auto_hide, before.taskbar_auto_hide);
}

#[test]
fn every_page_builds() {
    let (mut app, _) = app();
    app.update(Message::Notices(true));
    for page in [
        Page::Main,
        Page::Settings,
        Page::Update,
        Page::TrayNotice,
        Page::Support,
    ] {
        app.update(Message::Show(page));
        app.view();
    }
}
