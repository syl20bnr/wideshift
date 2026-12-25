//! What WideShift remembers, and how it survives crashes and upgrades.
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{ErrorKind, Write as _},
    os::windows::ffi::OsStrExt as _,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use windows::{
    Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    core::PCWSTR,
};

use crate::{app::ToggleOptions, audio::OutputSnapshot, display::Resolution};

const CURRENT_SETTINGS_VERSION: u8 = 2;
const CURRENT_MODE_STATE_VERSION: u8 = 2;
const SETTINGS_FILE: &str = "settings.ron";
const MODE_STATE_FILE: &str = "mode-state.ron";
/// Where Borderless Gaming Desktop, the app's name before 4.0, kept its files.
const LEGACY_FOLDER: &str = r"win11-borderless-gaming-desktop\data";
const LEGACY_SETTINGS_FILE: &str = "app.ron";
const LEGACY_SETTINGS_KEY: &str = "gui-settings";

/// What the last run left behind.
pub struct Saved {
    pub settings: Settings,
    /// The settings come from Borderless Gaming Desktop.
    pub imported: bool,
    pub errors: Vec<String>,
}

pub struct Store {
    folder: PathBuf,
    legacy: PathBuf,
}

impl Store {
    /// The profile folder of the current user.
    pub fn open() -> Result<Self, String> {
        let roaming = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or("Windows did not provide an application-data directory.")?;
        Self::open_in(&roaming)
    }

    fn open_in(roaming: &Path) -> Result<Self, String> {
        let folder = roaming.join("WideShift");
        fs::create_dir_all(&folder)
            .map_err(|error| format!("Could not create {}: {error}", folder.display()))?;
        Ok(Self {
            folder,
            legacy: roaming.join(LEGACY_FOLDER),
        })
    }

    /// `taskbar_hidden` settles which mode the first versions were in.
    pub fn load(&self, taskbar_hidden: impl FnOnce() -> bool) -> Saved {
        let mut errors = Vec::new();
        let mut note = |result: Result<_, String>| {
            result.unwrap_or_else(|e| {
                errors.push(e);
                None
            })
        };
        let current = note(read_ron::<Settings>(&self.folder.join(SETTINGS_FILE)));
        let mut imported = false;
        let mut settings = current.unwrap_or_else(|| {
            let legacy = note(self.legacy_settings());
            imported = legacy.is_some();
            legacy.unwrap_or_default()
        });
        migrate_settings(&mut settings, taskbar_hidden);

        // The mode has a file of its own, written before Windows changes.
        let mode = self.folder.join(MODE_STATE_FILE);
        let legacy = self.legacy.join(MODE_STATE_FILE);
        let source = if !mode.exists() && legacy.exists() {
            &legacy
        } else {
            &mode
        };
        match load_durable_mode_state_at(source) {
            Ok(state) => {
                if let Some(state) = state {
                    state.apply_to_settings(&mut settings);
                }
            }
            Err(error) => errors.push(format!("Persistent mode state is unavailable: {error}")),
        }
        if imported && let Err(error) = self.save(&settings) {
            errors.push(error);
        }
        Saved {
            settings,
            imported,
            errors,
        }
    }

    fn legacy_settings(&self) -> Result<Option<Settings>, String> {
        let path = self.legacy.join(LEGACY_SETTINGS_FILE);
        let Some(values) = read_ron::<HashMap<String, String>>(&path)? else {
            return Ok(None);
        };
        values
            .get(LEGACY_SETTINGS_KEY)
            .map(|text| ron::from_str(text))
            .transpose()
            .map_err(|error| format!("Could not import {}: {error}", path.display()))
    }

    /// Commits the mode first: it is what a crash must not lose.
    pub fn save(&self, settings: &Settings) -> Result<(), String> {
        save_ron(
            &self.folder.join(MODE_STATE_FILE),
            &DurableModeState::from_settings(settings),
        )?;
        save_ron(&self.folder.join(SETTINGS_FILE), settings)
    }
}

fn read_ron<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Could not read {}: {error}", path.display())),
    };
    ron::from_str(&text)
        .map(Some)
        .map_err(|error| format!("Could not decode {}: {error}", path.display()))
}

fn save_ron(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let text = ron::to_string(value)
        .map_err(|error| format!("Could not encode {}: {error}", path.display()))?;
    write_atomically(path, &text)
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct FeatureChoices {
    pub change_resolution: bool,
    pub change_output_device: bool,
    pub taskbar_auto_hide: bool,
    pub desktop_icons: bool,
    pub desktop_background: bool,
    pub minimize_all_windows: bool,
}

#[allow(clippy::derivable_impls)]
impl Default for FeatureChoices {
    fn default() -> Self {
        Self {
            change_resolution: true,
            change_output_device: false,
            taskbar_auto_hide: true,
            desktop_icons: true,
            desktop_background: true,
            minimize_all_windows: true,
        }
    }
}

impl FeatureChoices {
    pub fn toggle_options(&self) -> ToggleOptions {
        ToggleOptions {
            taskbar_auto_hide: self.taskbar_auto_hide,
            desktop_icons: self.desktop_icons,
            desktop_background: self.desktop_background,
            minimize_all_windows: self.minimize_all_windows,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ResolutionProfile {
    Desktop,
    Gaming,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PendingResolution {
    pub profile: ResolutionProfile,
    pub target: Resolution,
}

impl PendingResolution {
    const fn desktop(target: Resolution) -> Self {
        Self {
            profile: ResolutionProfile::Desktop,
            target,
        }
    }

    pub const fn gaming(target: Resolution) -> Self {
        Self {
            profile: ResolutionProfile::Gaming,
            target,
        }
    }

    const fn for_mode(gaming_mode_active: bool, target: Resolution) -> Self {
        if gaming_mode_active {
            Self::gaming(target)
        } else {
            Self::desktop(target)
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default = "legacy_settings_version")]
    pub settings_version: u8,
    pub gaming_mode_active: bool,
    pub features: FeatureChoices,
    pub active_mode_features: Option<FeatureChoices>,
    pub taskbar_auto_hide_before_activation: Option<bool>,
    pub desktop_resolution: Option<Resolution>,
    pub gaming_resolution: Option<Resolution>,
    pub gaming_output_device_id: Option<String>,
    pub output_before_activation: Option<OutputSnapshot>,
    pub pending_resolution: Option<PendingResolution>,
    #[serde(default, skip_serializing, rename = "pending_resolution_target")]
    pub(crate) legacy_pending_resolution_target: Option<Resolution>,
    pub sounds_enabled: bool,
    /// Loudness of the sounds in percent.
    pub sound_volume: u8,
    #[serde(skip)]
    pub startup_at_login: bool,
    pub startup_minimized: bool,
    pub window_transparency: u8,
    pub tray_close_notice_acknowledged: bool,
    /// When the first run of WideShift was, in seconds since 1970.
    pub first_used: Option<u64>,
    /// Whether the invitation to sponsor WideShift was on screen.
    pub invited: bool,
}

const fn legacy_settings_version() -> u8 {
    0
}

#[allow(clippy::derivable_impls)]
impl Default for Settings {
    fn default() -> Self {
        Self {
            settings_version: CURRENT_SETTINGS_VERSION,
            gaming_mode_active: false,
            features: FeatureChoices::default(),
            active_mode_features: None,
            taskbar_auto_hide_before_activation: None,
            desktop_resolution: None,
            gaming_resolution: None,
            gaming_output_device_id: None,
            output_before_activation: None,
            pending_resolution: None,
            legacy_pending_resolution_target: None,
            sounds_enabled: true,
            sound_volume: 100,
            startup_at_login: false,
            startup_minimized: false,
            window_transparency: 0,
            tray_close_notice_acknowledged: false,
            first_used: None,
            invited: false,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
struct DurableModeState {
    version: u8,
    active: bool,
    active_mode_features: Option<FeatureChoices>,
    taskbar_auto_hide_before_activation: Option<bool>,
    output_before_activation: Option<OutputSnapshot>,
    pending_resolution: Option<PendingResolution>,
    #[serde(default, skip_serializing, rename = "pending_resolution_target")]
    pub(crate) legacy_pending_resolution_target: Option<Resolution>,
}

impl Default for DurableModeState {
    fn default() -> Self {
        Self {
            version: CURRENT_MODE_STATE_VERSION,
            active: false,
            active_mode_features: None,
            taskbar_auto_hide_before_activation: None,
            output_before_activation: None,
            pending_resolution: None,
            legacy_pending_resolution_target: None,
        }
    }
}

impl DurableModeState {
    fn from_settings(settings: &Settings) -> Self {
        Self {
            version: CURRENT_MODE_STATE_VERSION,
            active: settings.gaming_mode_active,
            active_mode_features: settings.active_mode_features.clone(),
            taskbar_auto_hide_before_activation: settings.taskbar_auto_hide_before_activation,
            output_before_activation: settings.output_before_activation.clone(),
            pending_resolution: settings.pending_resolution,
            legacy_pending_resolution_target: None,
        }
    }

    fn apply_to_settings(&self, settings: &mut Settings) {
        settings.gaming_mode_active = self.active;
        settings.active_mode_features = self.active_mode_features.clone();
        settings.taskbar_auto_hide_before_activation = self.taskbar_auto_hide_before_activation;
        settings.output_before_activation = self.output_before_activation.clone();
        settings.pending_resolution = self.pending_resolution;
        settings.legacy_pending_resolution_target = None;
    }
}

fn migrate_durable_mode_state(state: &mut DurableModeState) -> Result<(), String> {
    if state.version == 1 {
        state.pending_resolution = state.pending_resolution.or_else(|| {
            state
                .legacy_pending_resolution_target
                .map(|target| PendingResolution::for_mode(state.active, target))
        });
        state.legacy_pending_resolution_target = None;
        state.version = CURRENT_MODE_STATE_VERSION;
        Ok(())
    } else if state.version == CURRENT_MODE_STATE_VERSION {
        Ok(())
    } else {
        Err(format!(
            "The saved mode-state version {} is unsupported.",
            state.version
        ))
    }
}

fn load_durable_mode_state_at(path: &Path) -> Result<Option<DurableModeState>, String> {
    let Some(mut state) = read_ron(path)? else {
        return Ok(None);
    };
    migrate_durable_mode_state(&mut state)?;
    Ok(Some(state))
}

/// Replaces a file in one step, so a crash leaves the old or the new one.
fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    let failed = |action: &str, error: &dyn std::fmt::Display| {
        format!("Could not {action} {}: {error}", path.display())
    };
    let mut file = File::create(&temporary).map_err(|error| failed("open", &error))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|error| failed("write", &error))?;
    drop(file);

    let [from, to] = [&temporary, path].map(wide_path);
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|error| failed("save", &error))
}

fn wide_path(path: impl AsRef<Path>) -> Vec<u16> {
    path.as_ref().as_os_str().encode_wide().chain([0]).collect()
}

fn migrate_settings(settings: &mut Settings, legacy_taskbar_auto_hide: impl FnOnce() -> bool) {
    if settings.settings_version >= CURRENT_SETTINGS_VERSION {
        return;
    }

    if settings.settings_version == 0 {
        // Before the app owned its mode state, taskbar auto-hide was the source
        // of truth. Consult it exactly once while migrating so an in-progress
        // Gaming session remains recoverable after upgrading.
        settings.gaming_mode_active = legacy_taskbar_auto_hide();
        if settings.gaming_mode_active {
            if settings.active_mode_features.is_none() {
                settings.active_mode_features = Some(settings.features.clone());
            }
            if settings.features.taskbar_auto_hide {
                // The legacy app always restored auto-hide to off.
                settings.taskbar_auto_hide_before_activation = Some(false);
            }
        } else {
            settings.active_mode_features = None;
            settings.taskbar_auto_hide_before_activation = None;
        }
    }

    if settings.settings_version < 2 {
        settings.pending_resolution = settings.pending_resolution.or_else(|| {
            settings
                .legacy_pending_resolution_target
                .map(|target| PendingResolution::for_mode(settings.gaming_mode_active, target))
        });
        settings.legacy_pending_resolution_target = None;
    }
    settings.settings_version = CURRENT_SETTINGS_VERSION;
}

pub fn cancel_pending_gaming_resolution(pending: &mut Option<PendingResolution>) -> bool {
    if pending.is_some_and(|pending| pending.profile == ResolutionProfile::Gaming) {
        *pending = None;
        true
    } else {
        false
    }
}

pub fn pending_resolution_for_mode(
    gaming_mode_active: bool,
    change_resolution: bool,
    target: Option<Resolution>,
) -> Option<PendingResolution> {
    if change_resolution {
        target.map(|target| PendingResolution::for_mode(gaming_mode_active, target))
    } else {
        None
    }
}

pub fn activation_choices(features: &FeatureChoices, change_resolution: bool) -> FeatureChoices {
    let mut choices = features.clone();
    choices.change_resolution &= change_resolution;
    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_enabled_by_default() {
        assert!(Settings::default().sounds_enabled);
    }

    #[test]
    fn the_uninstaller_recognizes_gaming_mode() {
        let uninstaller = include_str!("../../../packaging/windows.iss");
        let mark = "active:true";
        assert!(uninstaller.contains(&format!("Pos('{mark}'")));
        assert!(uninstaller.contains(&format!(r"WideShift\{MODE_STATE_FILE}")));
        for active in [true, false] {
            let state = DurableModeState {
                active,
                active_mode_features: Some(FeatureChoices::default()),
                ..DurableModeState::default()
            };
            let text = ron::to_string(&state).unwrap();
            assert_eq!(text.contains(mark), active, "{text}");
        }
    }

    #[test]
    fn taskbar_auto_hide_is_enabled_by_default() {
        assert!(Settings::default().features.taskbar_auto_hide);
    }

    #[test]
    fn resolution_changes_are_enabled_by_default() {
        assert!(Settings::default().features.change_resolution);
    }

    #[test]
    fn audio_output_changes_are_opt_in() {
        assert!(!Settings::default().features.change_output_device);
        assert!(Settings::default().gaming_output_device_id.is_none());
    }

    #[test]
    fn activation_without_resolution_preserves_every_other_configured_action() {
        let configured = FeatureChoices::default();

        let choices = activation_choices(&configured, false);

        assert!(!choices.change_resolution);
        assert_eq!(
            choices.change_output_device,
            configured.change_output_device
        );
        assert_eq!(choices.taskbar_auto_hide, configured.taskbar_auto_hide);
        assert_eq!(choices.desktop_icons, configured.desktop_icons);
        assert_eq!(choices.desktop_background, configured.desktop_background);
        assert_eq!(
            choices.minimize_all_windows,
            configured.minimize_all_windows
        );
    }

    #[test]
    fn unchecked_resolution_change_does_not_create_a_pending_transition() {
        let gaming = Resolution::new(3440, 1440);

        assert_eq!(pending_resolution_for_mode(true, false, Some(gaming)), None);
        assert_eq!(
            pending_resolution_for_mode(false, false, Some(gaming)),
            None
        );
    }

    #[test]
    fn checked_resolution_change_targets_the_requested_mode() {
        let gaming = Resolution::new(3440, 1440);
        let desktop = Resolution::new(5120, 1440);

        assert_eq!(
            pending_resolution_for_mode(true, true, Some(gaming)),
            Some(PendingResolution::gaming(gaming))
        );
        assert_eq!(
            pending_resolution_for_mode(false, true, Some(desktop)),
            Some(PendingResolution::desktop(desktop))
        );
    }

    #[test]
    fn legacy_gaming_mode_migrates_to_persisted_state() {
        let mut settings = Settings {
            settings_version: 0,
            active_mode_features: None,
            ..Settings::default()
        };

        migrate_settings(&mut settings, || true);

        assert_eq!(settings.settings_version, CURRENT_SETTINGS_VERSION);
        assert!(settings.gaming_mode_active);
        assert!(settings.active_mode_features.is_some());
        assert_eq!(settings.taskbar_auto_hide_before_activation, Some(false));
    }

    #[test]
    fn legacy_taskbar_state_wins_over_a_stale_action_snapshot() {
        let mut settings = Settings {
            settings_version: 0,
            active_mode_features: Some(FeatureChoices::default()),
            taskbar_auto_hide_before_activation: Some(false),
            ..Settings::default()
        };

        migrate_settings(&mut settings, || false);

        assert!(!settings.gaming_mode_active);
        assert!(settings.active_mode_features.is_none());
        assert_eq!(settings.taskbar_auto_hide_before_activation, None);
    }

    #[test]
    fn saved_feature_choices_without_resolution_checkbox_keep_legacy_behavior() {
        let settings: Settings = ron::from_str(
            "(settings_version:2,features:(taskbar_auto_hide:false,desktop_icons:false,desktop_background:false,minimize_all_windows:false))",
        )
        .unwrap();

        assert!(settings.features.change_resolution);
    }

    #[test]
    fn legacy_pending_resolution_is_typed_from_the_persisted_mode() {
        let mut settings: Settings = ron::from_str(
            "(settings_version:1,gaming_mode_active:false,pending_resolution_target:Some((width:3440,height:1440)))",
        )
        .unwrap();

        migrate_settings(&mut settings, || true);

        assert_eq!(settings.settings_version, CURRENT_SETTINGS_VERSION);
        assert_eq!(
            settings.pending_resolution,
            Some(PendingResolution::desktop(Resolution::new(3440, 1440)))
        );
        assert!(settings.legacy_pending_resolution_target.is_none());
    }

    #[test]
    fn legacy_durable_pending_resolution_migrates_and_updates_its_version() {
        let mut state: DurableModeState = ron::from_str(
            "(version:1,active:true,pending_resolution_target:Some((width:2560,height:1440)))",
        )
        .unwrap();

        migrate_durable_mode_state(&mut state).unwrap();
        assert_eq!(state.version, CURRENT_MODE_STATE_VERSION);
        assert_eq!(
            state.pending_resolution,
            Some(PendingResolution::gaming(Resolution::new(2560, 1440)))
        );
        assert!(state.legacy_pending_resolution_target.is_none());
    }

    #[test]
    fn changing_gaming_resolution_preserves_a_desktop_retry() {
        let pending = PendingResolution::desktop(Resolution::new(5120, 1440));
        let mut saved = Some(pending);

        assert!(!cancel_pending_gaming_resolution(&mut saved));
        assert_eq!(saved, Some(pending));
    }

    #[test]
    fn changing_gaming_resolution_cancels_only_a_gaming_retry() {
        let mut saved = Some(PendingResolution::gaming(Resolution::new(3440, 1440)));

        assert!(cancel_pending_gaming_resolution(&mut saved));
        assert!(saved.is_none());
    }

    #[test]
    fn current_persisted_mode_ignores_external_taskbar_changes() {
        let mut settings = Settings {
            gaming_mode_active: false,
            ..Settings::default()
        };

        migrate_settings(&mut settings, || true);

        assert!(!settings.gaming_mode_active);
        assert!(settings.active_mode_features.is_none());
    }

    #[test]
    fn application_behavior_has_safe_defaults() {
        let settings = Settings::default();

        assert!(!settings.startup_at_login);
        assert!(!settings.startup_minimized);
        assert_eq!(settings.window_transparency, 0);
    }

    fn gaming_settings() -> Settings {
        Settings {
            features: FeatureChoices {
                change_resolution: false,
                ..FeatureChoices::default()
            },
            gaming_mode_active: true,
            active_mode_features: Some(FeatureChoices::default()),
            taskbar_auto_hide_before_activation: Some(true),
            gaming_resolution: Some(Resolution::new(3440, 1440)),
            gaming_output_device_id: Some("gaming-speakers".to_owned()),
            output_before_activation: Some(OutputSnapshot {
                console: "desktop-console".to_owned(),
                multimedia: "desktop-media".to_owned(),
                communications: "desktop-comms".to_owned(),
            }),
            pending_resolution: Some(PendingResolution::gaming(Resolution::new(3440, 1440))),
            ..Settings::default()
        }
    }

    fn assert_gaming(settings: &Settings) {
        let expected = gaming_settings();
        assert_eq!(
            ron::to_string(settings).unwrap(),
            ron::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn settings_and_mode_survive_a_restart() {
        let roaming = tempfile::tempdir().unwrap();
        let store = Store::open_in(roaming.path()).unwrap();
        let first = store.load(|| false);
        assert!(!first.imported && first.errors.is_empty());
        assert!(!first.settings.gaming_mode_active);

        store.save(&gaming_settings()).unwrap();
        let again = store.load(|| panic!("the saved version is current"));
        assert!(!again.imported && again.errors.is_empty());
        assert_gaming(&again.settings);
    }

    #[test]
    fn a_running_gaming_mode_is_imported_from_the_old_name_once() {
        let roaming = tempfile::tempdir().unwrap();
        let legacy = roaming.path().join(LEGACY_FOLDER);
        fs::create_dir_all(&legacy).unwrap();
        // The old app saved its mode first, so the mode file wins.
        let stale = Settings {
            gaming_mode_active: false,
            active_mode_features: None,
            ..gaming_settings()
        };
        let values = HashMap::from([
            ("window".to_owned(), "()".to_owned()),
            (
                LEGACY_SETTINGS_KEY.to_owned(),
                ron::to_string(&stale).unwrap(),
            ),
        ]);
        save_ron(&legacy.join(LEGACY_SETTINGS_FILE), &values).unwrap();
        let mode = DurableModeState::from_settings(&gaming_settings());
        save_ron(&legacy.join(MODE_STATE_FILE), &mode).unwrap();

        let store = Store::open_in(roaming.path()).unwrap();
        let saved = store.load(|| false);
        assert!(saved.imported && saved.errors.is_empty());
        assert_gaming(&saved.settings);

        // What the old app does later no longer matters.
        fs::remove_dir_all(&legacy).unwrap();
        let saved = store.load(|| false);
        assert!(!saved.imported);
        assert_gaming(&saved.settings);
    }

    #[test]
    fn a_failed_write_keeps_the_previous_mode() {
        let roaming = tempfile::tempdir().unwrap();
        let store = Store::open_in(roaming.path()).unwrap();
        store.save(&gaming_settings()).unwrap();
        fs::create_dir(store.folder.join("mode-state.tmp")).unwrap();
        assert!(store.save(&Settings::default()).is_err());
        assert_gaming(&store.load(|| false).settings);
    }

    #[test]
    fn unreadable_settings_are_reported_and_replaced_by_defaults() {
        let roaming = tempfile::tempdir().unwrap();
        let store = Store::open_in(roaming.path()).unwrap();
        fs::write(store.folder.join(SETTINGS_FILE), "nonsense").unwrap();
        let saved = store.load(|| false);
        assert_eq!(saved.errors.len(), 1);
        assert!(saved.settings.features.taskbar_auto_hide);
    }
}
