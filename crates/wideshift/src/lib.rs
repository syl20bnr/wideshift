//! WideShift switches an ultrawide Windows desktop into Gaming Mode and back.
mod app;
mod audio;
mod beat;
mod behavior;
mod chrome;
mod demo;
mod display;
mod instance;
mod session;
mod settings;
mod sound;
mod system;
mod tray;
pub mod update;
mod view;

use std::{cell::RefCell, rc::Rc, time::SystemTime};

use ueye::host::{WindowAction, WindowEvent};

pub use demo::Demo;
pub use display::Resolution;
pub use instance::{Guard, Launch, acquire};
pub use session::Session;
pub use settings::{FeatureChoices, PendingResolution, Settings};
pub use view::{App, Page};

pub const NAME: &str = "WideShift";
/// Starts the previous version again after an update that did not start.
pub const UPDATE_FAILED: &str = "--update-failed";

/// Runs the app until it quits. Returns the update to launch, once the caller
/// has let go of the instance.
pub fn run() -> Result<Option<update::Restart>, String> {
    let has = |argument| std::env::args_os().any(|given| given == argument);
    let minimized = has(behavior::START_MINIMIZED_ARGUMENT);
    let update_failed = has(UPDATE_FAILED);

    let store = settings::Store::open()?;
    let mut saved = store.load(app::taskbar_auto_hide_enabled);
    if saved.imported
        && let Err(error) = behavior::migrate_startup_at_login(saved.settings.startup_minimized)
    {
        saved.errors.push(error);
    }
    match behavior::startup_at_login_enabled() {
        Ok(enabled) => saved.settings.startup_at_login = enabled,
        Err(error) => saved.errors.push(error),
    }
    if update_failed {
        saved
            .errors
            .push("The update could not start, so the previous version is back.".into());
    }
    let system = Box::new(system::Windows::new(store));
    let mut session = Session::new(saved.settings, saved.errors, system);
    session.remember_first_use(SystemTime::now());

    let restart = Rc::new(RefCell::new(None));
    let finished = restart.clone();
    ueye::host::run_started_with(
        move |start| App::start(session, finished, start.waker),
        chrome::options(),
        move |app: &App, dispatch, event| match event {
            WindowEvent::Opened if minimized => WindowAction::Hide,
            WindowEvent::CloseRequested if app.asks_before_closing() => {
                dispatch.send(view::Message::CloseWindow);
                WindowAction::Show
            }
            _ => app.respond(event),
        },
    )
    .map_err(|error| error.to_string())?;
    Ok(restart.take())
}
