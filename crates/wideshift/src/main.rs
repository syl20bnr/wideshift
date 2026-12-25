#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

use wideshift::{Launch, NAME};
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::HSTRING,
};

fn show_error(error: &str) {
    eprintln!("{error}");
    let _ = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(error),
            &HSTRING::from(NAME),
            MB_OK | MB_ICONERROR,
        )
    };
}

fn launch() -> Result<(), String> {
    let guard = match wideshift::acquire().map_err(|error| error.to_string())? {
        Launch::First(guard) => guard,
        Launch::Second => return Ok(()),
        Launch::Legacy => {
            return Err(
                "Quit Borderless Gaming Desktop from its tray icon first. WideShift is its new version and keeps your settings."
                    .into(),
            );
        }
    };
    let restart = wideshift::run()?;
    // The updated version takes the instance over.
    drop(guard);
    restart.map_or(Ok(()), |restart| {
        restart.launch().map_err(|error| format!("{error:#}"))
    })
}

fn main() -> ExitCode {
    match launch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            show_error(&format!("WideShift could not start.\n\n{error}"));
            ExitCode::FAILURE
        }
    }
}
