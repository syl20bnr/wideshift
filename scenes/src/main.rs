//! Every screen of WideShift with made-up settings, for screenshots and
//! checks. Nothing here touches the desktop.
use ueye_iced_testkit::{Scene, SceneList};
use wideshift::{
    App, Demo, Page, PendingResolution, Resolution, Session, Settings,
    update::{Change, ChangeKind, Release, Status},
};

fn settings() -> Settings {
    let mut settings = Settings::default();
    settings.gaming_resolution = Some(Resolution::new(2560, 1440));
    settings.gaming_output_device_id = Some("headset".into());
    settings.features.change_output_device = true;
    settings
}

fn session(settings: Settings) -> Session {
    Session::new(settings, Vec::new(), Box::new(Demo::default()))
}

fn gaming() -> Settings {
    let mut settings = settings();
    settings.gaming_mode_active = true;
    settings.active_mode_features = Some(settings.features.clone());
    settings
}

fn release() -> Status {
    let change = |kind, summary: &str| Change {
        kind,
        summary: summary.into(),
    };
    Status::Available(Release {
        version: "9.1.0".into(),
        obstacle: None,
        changes: vec![
            change(ChangeKind::Feature, "Pick a loadout for each game."),
            change(ChangeKind::Fix, "Find headsets that wake up late."),
        ],
    })
}

fn main() {
    let scenes = [
        Scene::new("desktop", || {
            App::scene(session(settings()), Page::Main, None)
        }),
        Scene::new("countdown", || {
            App::scene(session(settings()), Page::Main, Some(1.7))
        }),
        Scene::new("gaming", || App::scene(session(gaming()), Page::Main, None)),
        Scene::new("problem", || {
            let mut settings = settings();
            settings.pending_resolution =
                Some(PendingResolution::gaming(Resolution::new(2560, 1440)));
            let errors = vec!["Audio output: The device is unplugged.".into()];
            let session = Session::new(settings, errors, Box::new(Demo::default()));
            App::scene(session, Page::Main, None)
        }),
        Scene::new("settings", || {
            App::scene(session(settings()), Page::Settings, None)
        }),
        Scene::new("support", || {
            App::scene(session(settings()), Page::Support, None)
        }),
        Scene::new("tray-notice", || {
            App::scene(session(settings()), Page::TrayNotice, None)
        }),
        Scene::new("update-notice", || {
            let mut app = App::scene(session(settings()), Page::Main, None);
            app.scene_update(release());
            app
        }),
        Scene::new("update", || {
            let mut app = App::scene(session(settings()), Page::Update, None);
            app.scene_update(release());
            app
        }),
    ];
    if let Err(error) = SceneList::from_slice(&scenes).run_cli() {
        eprintln!("{error:#}");
        std::process::exit(1);
    }
}
