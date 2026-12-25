//! The WideShift window.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use ueye::{
    core::{
        frame::{EventFlow, WindowEvent, WindowRequest},
        state::StateStyle,
        theme::{ColorRole, Emphasis, Paint, Space},
    },
    host::{WindowAction, WindowEvent as DesktopEvent, WindowWaker},
    prelude::*,
    primitives::Pressable,
};

use crate::{
    chrome::{self, DIM, FAINT, GREEN, LG, MD, ORANGE, PURPLE, SM, XS, display, shimmer},
    display::Resolution,
    session::{Phase, Session},
    tray::{Command, Status as TrayStatus, Tray, Update as TrayUpdate},
    update::{Restart, Status, Updates},
};

mod hero;
mod pen;
mod settings;
mod sponsors;
mod support;
mod trigger;
mod updates;

use hero::{Clock, Hero};
use trigger::Tile;

const REPOSITORY: &str = "https://github.com/syl20bnr/wideshift";
const AUTHOR: &str = "https://github.com/syl20bnr";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const ZERO: Space = Space::Custom(0.);
/// Time between passes while a mode is on its way.
const PULSE: Duration = Duration::from_millis(15);

type View = Element<Message>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Main,
    Settings,
    Update,
    /// Tells once that closing the window keeps the app in the tray.
    TrayNotice,
    /// Thanks once for a week with WideShift.
    Support,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Feature {
    Taskbar,
    Icons,
    Wallpaper,
    Windows,
    Resolution,
    Output,
}

#[derive(Clone, Debug)]
pub enum Message {
    Show(Page),
    Switch,
    Feature(Feature),
    Resolution(Resolution),
    Output(String),
    RetryResolution,
    Login(bool),
    Minimized(bool),
    Sounds(bool),
    Volume(u8),
    Transparency(u8),
    CloseWindow,
    AcceptTray,
    CheckUpdate,
    InstallUpdate,
    DismissUpdate,
    Notices(bool),
    Sponsor,
    Browse(&'static str),
}

/// What only the running app has. Scenes and tests go without it.
struct Desktop {
    tray: Tray,
    commands: Receiver<Command>,
    waker: WindowWaker,
}

pub struct App {
    session: Session,
    updates: Updates,
    /// Where a verified update waits for the window to close.
    restart: Rc<RefCell<Option<Restart>>>,
    page: Page,
    /// Whether the third-party notices are open.
    notices: bool,
    desktop: Option<Desktop>,
    /// What the window itself should do after this pass.
    window: Cell<Option<WindowAction>>,
    /// Showing a window resets its style, and with it the transparency.
    restyle: bool,
    quit: bool,
    /// Passes keep coming while something is due, also while hidden.
    pulse: Option<Sender<()>>,
    /// The phase on screen, and the start of its countdown.
    shown: Option<(Phase, Option<Instant>)>,
    still: Option<f32>,
}

fn row() -> Row<Message> {
    Row::new().align(Align::Center).width(Length::Fill).gap(SM)
}

fn group() -> Column<Message> {
    Column::new().width(Length::Fill).gap(SM)
}

fn section(text: &str) -> Label<Message> {
    display(text.to_uppercase()).size(Size::Xxs).color(PURPLE)
}

/// Corner marks cover the fill of a button. Outside of a card they need the
/// color of the page.
fn page_button(label: &str) -> Button<Message> {
    Button::new(label).patch(|patch| {
        patch.with_surface(|surface| surface.with_marks(|marks| marks.paint(page_background())))
    })
}

fn page_background() -> StateStyle<Paint> {
    StateStyle::from_base(ColorRef::Role(ColorRole::Background).into())
}

fn page_icon(icon: Icon, label: &str, message: Message) -> IconButton<Message> {
    IconButton::new(icon, label)
        .intent(Intent::Neutral)
        .patch(|patch| {
            patch.with_surface(|surface| {
                surface
                    .fill(StateStyle::from_base(Paint::None))
                    .with_marks(|marks| marks.paint(page_background()))
            })
        })
        .on_press(message)
}

impl App {
    fn new(session: Session, updates: Updates) -> Self {
        Self {
            session,
            updates,
            restart: Rc::default(),
            page: Page::Main,
            notices: false,
            desktop: None,
            window: Cell::new(None),
            restyle: true,
            quit: false,
            pulse: None,
            shown: None,
            still: None,
        }
    }

    /// A window for scenes, which looks the same on every run.
    pub fn scene(session: Session, page: Page, countdown: Option<f32>) -> Self {
        chrome::register_logo_font();
        let mut app = Self::new(session, Updates::idle());
        app.page = page;
        app.still = countdown;
        app
    }

    pub fn scene_update(&mut self, status: Status) {
        self.updates.status = status;
    }

    /// Must run on the thread of the window, which owns the tray icon.
    pub fn start(
        session: Session,
        restart: Rc<RefCell<Option<Restart>>>,
        waker: WindowWaker,
    ) -> Result<Self, String> {
        let wake = waker.clone();
        let (tray, sender, commands) = Tray::new(move || wake.wake())?;
        crate::instance::listen(sender, waker.clone());
        let mut app = Self::new(session, Updates::start(waker.clone()));
        app.restart = restart;
        app.desktop = Some(Desktop {
            tray,
            commands,
            waker,
        });
        app.sync_tray();
        Ok(app)
    }

    /// Answers the desktop on behalf of the window.
    pub fn respond(&self, event: DesktopEvent) -> WindowAction {
        match self.window.take() {
            Some(action) => action,
            None if event == DesktopEvent::CloseRequested => WindowAction::Hide,
            None => WindowAction::Default,
        }
    }

    pub fn asks_before_closing(&self) -> bool {
        !self.session.settings.tray_close_notice_acknowledged
    }

    fn phase(&self) -> Phase {
        match self.still {
            Some(at) if at < 3. => Phase::Countdown(3 - at as u8),
            Some(at) if at < 4. => Phase::Activating,
            _ => self.session.phase(Instant::now()),
        }
    }

    fn switch(&mut self, change_resolution: bool) {
        self.session.switch(change_resolution, Instant::now());
        self.keep_passing();
    }

    /// Passes come until nothing is due any more.
    fn keep_passing(&mut self) {
        let Some(desktop) = &self.desktop else {
            return;
        };
        // Timed frames stop while the window is hidden, but the tray can
        // still start a countdown.
        let waker = desktop.waker.clone();
        let (pulse, stopped) = mpsc::channel();
        self.pulse = Some(pulse);
        thread::spawn(move || {
            while let Err(mpsc::RecvTimeoutError::Timeout) = stopped.recv_timeout(PULSE) {
                waker.wake();
            }
        });
    }

    fn sync_tray(&mut self) {
        let now = Instant::now();
        let bright = self.session.is_blink_bright(now);
        let status = self.tray_status();
        if let Some(desktop) = &mut self.desktop
            && let Err(error) = desktop.tray.show(status, bright)
        {
            self.session
                .report(format!("Could not update the tray icon: {error}"));
        }
    }

    fn tray_status(&self) -> TrayStatus {
        let settings = &self.session.settings;
        let active = settings.active_mode_features.as_ref();
        TrayStatus {
            phase: self.phase(),
            desktop: settings.desktop_resolution,
            game: self.game(),
            features: active.unwrap_or(&settings.features).clone(),
            editable: self.session.is_editable(),
            sounds: settings.sounds_enabled,
            update: match &self.updates.status {
                Status::Current => None,
                Status::Checking => Some(TrayUpdate::Checking),
                Status::Installing => Some(TrayUpdate::Installing),
                Status::Available(release) => Some(TrayUpdate::Available(release.version.clone())),
                Status::Failed(_) => Some(TrayUpdate::Failed),
            },
        }
    }

    fn show_window(&mut self) {
        self.window.set(Some(WindowAction::Show));
        self.restyle = true;
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Open => {
                self.show_window();
                if self.page == Page::Support {
                    self.page = Page::Main;
                }
                if !self.session.is_switching() {
                    self.session.refresh_devices();
                }
            }
            Command::Switch => self.switch(true),
            Command::SwitchWithoutResolution => {
                if !self.session.settings.gaming_mode_active {
                    self.switch(false);
                }
            }
            Command::Settings => {
                self.show_window();
                self.page = Page::Settings;
            }
            Command::Feature(feature) => self.update(Message::Feature(feature)),
            Command::Sounds => {
                let sounds = self.session.settings.sounds_enabled;
                self.update(Message::Sounds(!sounds));
            }
            Command::ReviewUpdate => {
                self.show_window();
                self.page = Page::Update;
            }
            Command::CheckUpdate => {
                self.show_window();
                self.update(Message::CheckUpdate);
            }
            Command::Quit => self.quit = true,
        }
    }

    fn footer(&self) -> View {
        let logo = include_bytes!("../../../brand/github.svg").as_slice();
        let logo = ueye::primitives::Icon::svg(logo).size(Size::Sm).color(DIM);
        let profile = Pressable::new(
            Row::new()
                .align(Align::Center)
                .gap(XS)
                .child(logo)
                .child(Label::caption("syl20bnr").color(DIM)),
        )
        .key("author")
        .label("GitHub, syl20bnr")
        .tooltip(AUTHOR)
        .on_press(Message::Browse(AUTHOR));
        let line = Row::new()
            .align(Align::Center)
            .gap(SM)
            .child(Label::caption("Created by Sylvain Benner").color(DIM))
            .child(profile);
        group()
            .align(Align::Center)
            .padding_symmetric(LG, SM)
            .child(line)
            .into()
    }

    fn page(&self, key: &'static str, content: Column<Message>) -> View {
        ScrollArea::new()
            .key(key)
            .width(Length::Fill)
            .height(Length::Fill)
            .child(content.gap(MD).padding_symmetric(Space::Custom(24.), SM))
            .into()
    }

    fn status(&self, phase: Phase) -> View {
        let (mode, color) = match phase {
            Phase::Desktop | Phase::EnterPressed => ("DESKTOP MODE", FAINT),
            Phase::Gaming | Phase::RestorePressed => ("GAMING MODE", GREEN),
            Phase::Activating => ("LOCKED IN", GREEN),
            _ => ("SHIFTING", ORANGE),
        };
        let settings = &self.session.settings;
        let current = if phase.is_gaming() && self.game().is_some() {
            settings.gaming_resolution
        } else {
            settings.desktop_resolution
        };
        let mut line = row().child(
            Column::new()
                .width(Length::Fill)
                .child(display(mode).size(Size::Xs).color(color)),
        );
        if let Some(resolution) = current {
            line = line.child(Label::caption(resolution.to_string()).color(FAINT));
        }
        line.into()
    }

    /// The resolution that Gaming Mode sets or has set.
    fn game(&self) -> Option<Resolution> {
        let settings = &self.session.settings;
        let features = settings
            .active_mode_features
            .as_ref()
            .unwrap_or(&settings.features);
        features
            .change_resolution
            .then_some(settings.gaming_resolution)
            .flatten()
    }

    fn main(&self) -> View {
        let phase = self.phase();
        let countdown = match (self.still, self.session.countdown_since()) {
            (Some(at), _) => Clock::At(at),
            (None, Some(since)) => Clock::Since(since),
            (None, None) => Clock::At(0.),
        };
        let settings = &self.session.settings;
        let native = self.session.resolutions.native;
        let hero = Hero {
            phase,
            countdown,
            native: native
                .or(settings.desktop_resolution)
                .unwrap_or(Resolution::new(3440, 1440)),
            game: self.game(),
        };
        let description = match self.game() {
            Some(game) => format!("{}, game at {game}", trigger::label(phase)),
            None => trigger::label(phase).into(),
        };
        let mut page = group()
            .child(self.status(phase))
            .child(hero.view(description))
            .child(trigger::trigger(phase, countdown, Message::Switch));
        if let Some(problems) = self.problems() {
            page = page.child(problems);
        }
        if let Some(card) = self.update_card() {
            page = page.child(card);
        }
        self.page("main-scroll", page.child(self.loadout()))
    }

    fn problems(&self) -> Option<View> {
        let session = &self.session;
        if session.errors.is_empty() && session.retry.is_none() {
            return None;
        }
        let warning = ColorRef::Intent(Intent::Warning, IntentSlot::Text);
        let mut list = group();
        for error in &session.errors {
            list = list.child(Label::new(error).size(Size::Xs).color(warning));
        }
        if let Some((_, error)) = &session.retry {
            list = list
                .child(Label::new(error).size(Size::Xs).color(warning))
                .child(
                    Button::new("Retry resolution")
                        .key("retry-resolution")
                        .size(Size::Sm)
                        .emphasis(Emphasis::Soft)
                        .icon(Icon::Refresh)
                        .on_press(Message::RetryResolution),
                );
        }
        Some(Surface::new().padding(Size::Md).child(list).into())
    }

    fn loadout(&self) -> View {
        let session = &self.session;
        let features = match &session.settings.active_mode_features {
            Some(active) if session.settings.gaming_mode_active => active,
            _ => &session.settings.features,
        };
        let tile = |key, icon, title, on, feature| {
            Tile {
                key,
                icon,
                title,
                on,
                enabled: session.is_editable(),
            }
            .view(Message::Feature(feature))
        };
        let pair = |left: View, right: View| {
            let half = |child| Column::new().width(Length::Fill).child(child);
            row().child(half(left)).child(half(right))
        };
        let taskbar = tile(
            "taskbar",
            Icon::PanelDocked,
            "Hide taskbar",
            features.taskbar_auto_hide,
            Feature::Taskbar,
        );
        let icons = tile(
            "icons",
            Icon::Tiles,
            "Hide desktop icons",
            features.desktop_icons,
            Feature::Icons,
        );
        let wallpaper = tile(
            "wallpaper",
            Icon::Image,
            "Black wallpaper",
            features.desktop_background,
            Feature::Wallpaper,
        );
        let windows = tile(
            "windows",
            Icon::Layers,
            "Minimize windows",
            features.minimize_all_windows,
            Feature::Windows,
        );
        let resolution = tile(
            "resolution",
            Icon::Monitor,
            "Switch resolution",
            features.change_resolution,
            Feature::Resolution,
        );
        let output = tile(
            "output",
            Icon::Volume,
            "Switch audio",
            features.change_output_device,
            Feature::Output,
        );
        group()
            .child(section("Loadout"))
            .child(pair(taskbar, icons))
            .child(pair(wallpaper, windows))
            .child(pair(resolution, self.resolution_select()))
            .child(pair(output, self.output_select()))
            .into()
    }

    fn resolution_select(&self) -> View {
        let resolutions = &self.session.resolutions;
        let choices = resolutions.choices.iter().map(|resolution| {
            let available = resolutions.available.contains(resolution);
            let note = if !available {
                " (unavailable)"
            } else if resolutions.native == Some(*resolution) {
                " (native)"
            } else {
                ""
            };
            let mut choice = Choice::new(key_of(*resolution), format!("{resolution}{note}"));
            choice.disabled = !available;
            choice
        });
        let mut select = Select::new("gaming-resolution", choices)
            .label("Gaming resolution")
            .label_visible(false)
            .placeholder("Gaming resolution")
            .size(Size::Md)
            .width(Length::Fill)
            .disabled(self.session.is_switching());
        if let Some(resolution) = self.session.settings.gaming_resolution {
            select = select.selected(key_of(resolution));
        }
        let choices = resolutions.choices.clone();
        let current = self.session.settings.gaming_resolution;
        select
            .on_select(move |key| {
                let found = choices.iter().find(|r| key_of(**r) == key.as_str());
                found
                    .copied()
                    .or(current)
                    .map_or(Message::Show(Page::Main), Message::Resolution)
            })
            .into()
    }

    fn output_select(&self) -> View {
        let outputs = &self.session.outputs;
        let selected = self.session.settings.gaming_output_device_id.as_ref();
        let mut choices: Vec<_> = outputs
            .iter()
            .map(|output| Choice::new(output.id.clone(), output.name.clone()))
            .collect();
        if let Some(id) = selected
            && !outputs.iter().any(|output| output.id == *id)
        {
            let mut choice = Choice::new(id.clone(), "Unplugged device");
            choice.disabled = true;
            choices.push(choice);
        }
        let mut select = Select::new("gaming-output", choices)
            .label("Gaming audio output")
            .label_visible(false)
            .placeholder("Choose a device")
            .size(Size::Md)
            .width(Length::Fill)
            .disabled(self.session.is_switching());
        if let Some(id) = selected {
            select = select.selected(id.clone());
        }
        select
            .on_select(|key| Message::Output(key.as_str().to_owned()))
            .into()
    }

    fn tray_notice(&self) -> View {
        let card = group()
            .align(Align::Center)
            .gap(LG)
            .child(display("Still in the game").size(Size::Lg))
            .child(Label::new(
                "Closing the window keeps WideShift in the system tray. Double-click its icon to come back, or right-click it to switch modes and quit.",
            ))
            .child(
                Button::new("Got it")
                    .key("accept-tray")
                    .intent(Intent::Primary)
                    .full_width(true)
                    .on_press(Message::AcceptTray),
            );
        let card = shimmer(Surface::new().padding(Size::Xl).child(card));
        self.page("notice-scroll", group().child(card))
    }
}

fn key_of(resolution: Resolution) -> String {
    format!("{}x{}", resolution.width, resolution.height)
}

impl Program for App {
    type Message = Message;

    fn update(&mut self, message: Message) {
        let session = &mut self.session;
        match message {
            Message::Show(page) => self.page = page,
            Message::Switch => self.switch(true),
            Message::Feature(feature) => session.edit_features(|features| {
                let value = match feature {
                    Feature::Taskbar => &mut features.taskbar_auto_hide,
                    Feature::Icons => &mut features.desktop_icons,
                    Feature::Wallpaper => &mut features.desktop_background,
                    Feature::Windows => &mut features.minimize_all_windows,
                    Feature::Resolution => &mut features.change_resolution,
                    Feature::Output => &mut features.change_output_device,
                };
                *value = !*value;
            }),
            Message::Resolution(resolution) => session.set_gaming_resolution(resolution),
            Message::Output(id) => session.set_gaming_output(id),
            Message::RetryResolution => session.retry_resolution(),
            Message::Login(on) => session.set_login(on, session.settings.startup_minimized),
            Message::Minimized(on) => session.set_login(session.settings.startup_at_login, on),
            Message::Sounds(on) => session.set_sounds(on),
            Message::Volume(percent) => {
                session.set_volume(percent, Instant::now());
                self.keep_passing();
            }
            Message::Transparency(percent) => session.set_transparency(percent),
            Message::CloseWindow => self.page = Page::TrayNotice,
            Message::AcceptTray => {
                session.acknowledge_tray();
                self.page = Page::Main;
                self.window.set(Some(WindowAction::Hide));
            }
            Message::CheckUpdate => {
                self.page = Page::Update;
                self.updates.check();
            }
            Message::InstallUpdate => self.updates.install(),
            Message::DismissUpdate => {
                self.updates.dismiss();
                self.page = Page::Main;
            }
            Message::Notices(open) => self.notices = open,
            Message::Sponsor => {
                if self.page == Page::Support {
                    self.page = Page::Main;
                }
                self.update(Message::Browse(support::SPONSOR));
            }
            Message::Browse(url) => {
                if open::that_detached(url).is_err() {
                    session.report(format!("Open {url} in your browser."));
                }
            }
        }
    }

    fn view(&self) -> View {
        let content = match self.page {
            Page::Main => self.main(),
            Page::Settings => self.settings_page(),
            Page::Update => self.update_page(),
            Page::TrayNotice => self.tray_notice(),
            Page::Support => self.support_page(),
        };
        let mut actions = Vec::new();
        if self.page == Page::Main {
            if self.updates.release().is_some() && self.update_card().is_none() {
                let update = page_icon(
                    Icon::Download,
                    "Update available",
                    Message::Show(Page::Update),
                );
                actions.push(update.key("review-update"));
            }
            let settings = page_icon(Icon::Settings, "Settings", Message::Show(Page::Settings));
            actions.push(settings.key("settings"));
        } else if !matches!(self.page, Page::TrayNotice | Page::Support) {
            let back = page_icon(Icon::Home, "Back", Message::Show(Page::Main));
            actions.push(back.key("back"));
        }
        chrome::shell(
            content,
            self.footer(),
            actions,
            self.phase() == Phase::Gaming,
        )
    }

    fn window(&mut self, event: &WindowEvent, requests: &mut Vec<WindowRequest>) -> EventFlow {
        if matches!(event, WindowEvent::Opened) {
            crate::update::cleanup();
        }
        let mut changed = self.updates.receive();
        while let Some(command) = self
            .desktop
            .as_ref()
            .and_then(|desktop| desktop.commands.try_recv().ok())
        {
            self.command(command);
            changed = true;
        }
        let errors = self.session.errors.len();
        self.session.tick(Instant::now());
        if self.session.take_invitation(Instant::now()) {
            self.page = Page::Support;
            self.show_window();
            changed = true;
        }
        if !self.session.is_waiting() {
            self.pulse = None;
        }
        if self.desktop.is_some() && self.restyle && crate::behavior::is_app_visible() {
            self.restyle = false;
            self.session.apply_transparency();
        }
        self.sync_tray();
        let shown = (self.phase(), self.session.countdown_since());
        if self.shown.replace(shown) != Some(shown) || self.session.errors.len() != errors {
            changed = true;
        }
        if let Some(restart) = self.updates.restart.take() {
            *self.restart.borrow_mut() = Some(restart);
            self.quit = true;
        }
        if self.quit {
            requests.push(WindowRequest::Close);
        }
        if changed {
            EventFlow::Consumed
        } else {
            EventFlow::Ignored
        }
    }
}

#[cfg(test)]
mod tests;
