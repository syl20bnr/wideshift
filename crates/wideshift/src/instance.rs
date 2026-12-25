//! One WideShift per user session. A second launch opens the window of the
//! first.
use std::{sync::mpsc::Sender, thread};

use ueye::host::WindowWaker;
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, CreateMutexW, INFINITE, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow},
    },
    core::{PCWSTR, w},
};

use crate::tray::Command;

const MUTEX: PCWSTR = w!(r"Local\syl20bnr.wideshift");
const OPEN: PCWSTR = w!(r"Local\syl20bnr.wideshift.open");
/// Held by Borderless Gaming Desktop, the app's name before 4.0.
const LEGACY_MUTEX: PCWSTR = w!(r"Local\syl20bnr.win11-borderless-gaming-desktop");

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Keeps other instances out until it is dropped.
pub struct Guard {
    _names: [Owned; 2],
}

pub enum Launch {
    First(Guard),
    /// Another WideShift runs and was asked to show its window.
    Second,
    /// The app still runs under its old name.
    Legacy,
}

pub fn acquire() -> windows::core::Result<Launch> {
    let Some(name) = claim(MUTEX)? else {
        let event = Owned(unsafe { CreateEventW(None, false, false, OPEN) }?);
        // Pass on the right to come to the front, which this launch has.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        unsafe { SetEvent(event.0) }?;
        return Ok(Launch::Second);
    };
    // Both names would fight over the same taskbar and resolution.
    Ok(match claim(LEGACY_MUTEX)? {
        Some(legacy) => Launch::First(Guard {
            _names: [name, legacy],
        }),
        None => Launch::Legacy,
    })
}

fn claim(name: PCWSTR) -> windows::core::Result<Option<Owned>> {
    let handle = Owned(unsafe { CreateMutexW(None, false, name) }?);
    let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    Ok((!taken).then_some(handle))
}

/// Opens the window for every later launch.
pub fn listen(commands: Sender<Command>, waker: WindowWaker) {
    thread::spawn(move || {
        let Ok(event) = (unsafe { CreateEventW(None, false, false, OPEN) }) else {
            return;
        };
        let event = Owned(event);
        while unsafe { WaitForSingleObject(event.0, INFINITE) } == WAIT_OBJECT_0
            && commands.send(Command::Open).is_ok()
        {
            waker.wake();
        }
    });
}
