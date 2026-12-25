use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::TempDir;

const PREFIX: &str = ".wideshift-update-";
const PENDING: &str = "pending-start";
const CLEANUP: &str = "WIDESHIFT_UPDATE_CLEANUP";

pub(super) struct Target {
    pub name: &'static str,
    exe: PathBuf,
    destination: PathBuf,
}

impl Target {
    pub fn current() -> Result<Self> {
        let exe = std::env::current_exe()?;
        ensure!(cfg!(target_arch = "x86_64"), "Updates require Windows x64.");
        Ok(Self {
            name: "WideShift-windows-x86_64.exe",
            destination: exe.clone(),
            exe,
        })
    }

    pub fn install(self, bytes: Vec<u8>) -> Result<Restart> {
        // Stage on the same filesystem so renames can't become partial copies.
        let work = tempfile::Builder::new()
            .prefix(PREFIX)
            .tempdir_in(parent(&self.destination)?)
            .context("Cannot write to the WideShift installation folder")?;
        let path = work.path().join(self.name);
        fs::write(&path, bytes)?;
        check_publisher(&path, &self.destination)?;
        let replacement = Replacement {
            work,
            destination: self.destination,
            staged: path,
        };
        Ok(Restart {
            exe: self.exe,
            replacement,
        })
    }
}

fn parent(path: &Path) -> Result<&Path> {
    path.parent()
        .context("Cannot locate the installation folder")
}

fn check_publisher(path: &Path, current: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Keep paths out of the script, including quotes in portable locations.
    // An Authenticode-signed install must keep the same Windows publisher.
    let windows = std::env::var_os("SystemRoot").context("Cannot locate Windows")?;
    let status = Command::new(Path::new(&windows).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .creation_flags(0x08000000) // CREATE_NO_WINDOW
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
            $ErrorActionPreference = 'Stop'
            Import-Module "$PSHOME/Modules/Microsoft.PowerShell.Security/Microsoft.PowerShell.Security.psd1"
            $old = Get-AuthenticodeSignature -LiteralPath $env:WIDESHIFT_CURRENT
            $new = Get-AuthenticodeSignature -LiteralPath $env:WIDESHIFT_NEW
            if ($old.Status -eq 'NotSigned' -and $new.Status -eq 'NotSigned') { exit 0 }
            if ($new.Status -ne 'Valid') { exit 1 }
            if ($old.Status -ne 'NotSigned' -and $old.SignerCertificate.Subject -ne $new.SignerCertificate.Subject) { exit 1 }
        "#])
        .env("WIDESHIFT_CURRENT", current)
        .env("WIDESHIFT_NEW", path)
        .status()?;
    ensure!(
        status.success(),
        "Windows could not verify the WideShift publisher."
    );
    Ok(())
}

/// Dropping an unlaunched update leaves the current executable intact.
pub struct Restart {
    exe: PathBuf,
    replacement: Replacement,
}

impl Restart {
    pub fn launch(self) -> Result<()> {
        let mut command = Command::new(&self.exe);
        self.replacement.activate(&mut command).inspect_err(|_| {
            // On failure, resume the restored version where possible.
            let _ = Command::new(&self.exe).arg(crate::UPDATE_FAILED).spawn();
        })
    }
}

struct Replacement {
    work: TempDir,
    destination: PathBuf,
    staged: PathBuf,
}

impl Replacement {
    fn activate(self, launch: &mut Command) -> Result<()> {
        let previous = self.work.path().join("previous");
        let pending = self.work.path().join(PENDING);
        fs::write(&pending, [])?;
        launch.env(CLEANUP, self.work.path().file_name().unwrap());
        fs::rename(&self.destination, &previous).context("Cannot move the old version")?;
        let result = fs::rename(&self.staged, &self.destination).and_then(|()| {
            start_replacement(launch, &pending).inspect_err(|_| {
                let _ = fs::rename(&self.destination, &self.staged);
            })
        });
        if let Err(error) = result {
            if fs::rename(&previous, &self.destination).is_err() {
                // Never delete the backup if the filesystem refused rollback.
                let backup = self.work.keep().join("previous");
                anyhow::bail!(
                    "Could not restore WideShift. Previous copy saved at {}",
                    backup.display()
                );
            }
            return Err(error).context("Could not restart WideShift. Previous version restored");
        }
        Ok(())
    }
}

/// Spawn can succeed even when the loader or profile initialization fails.
/// Only roll back a process known to have exited. A slow start or a native
/// permission prompt must never trigger a second instance.
fn start_replacement(launch: &mut Command, pending: &Path) -> std::io::Result<()> {
    let mut child = launch.spawn()?;
    for _ in 0..200 {
        let status = child.try_wait();
        if !pending.exists() {
            return Ok(());
        }
        if let Ok(Some(status)) = status {
            return Err(std::io::Error::other(format!(
                "WideShift exited during startup ({status})"
            )));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

/// Acknowledge startup after the window opened.
/// Only collect our own fixed backup inside a sibling staging directory.
pub fn cleanup() {
    if let Ok(token) = std::env::var(CLEANUP)
        && let Some(suffix) = token.strip_prefix(PREFIX)
        && !suffix.is_empty()
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
        && let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let dir = parent.join(token);
        if dir.is_symlink() {
            return;
        }
        let Ok(()) = fs::remove_file(dir.join(PENDING)) else {
            return;
        };
        // The previous executable may stay locked until the old tray exits.
        std::thread::spawn(move || {
            for _ in 0..60 {
                if !dir.is_dir() || dir.is_symlink() {
                    break;
                }
                let _ = fs::remove_file(dir.join("previous"));
                if fs::remove_dir(&dir).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restores_previous_file_if_replacement_cannot_start() -> Result<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("wideshift");
        fs::write(&destination, b"previous")?;
        let work = tempfile::tempdir_in(root.path())?;
        let staged = work.path().join("replacement");
        fs::write(&staged, b"new")?;
        let replacement = Replacement {
            work,
            destination: destination.clone(),
            staged,
        };
        let missing = root.path().join("missing");
        assert!(replacement.activate(&mut Command::new(missing)).is_err());
        assert_eq!(fs::read(destination)?, b"previous");
        Ok(())
    }

    #[test]
    fn restores_previous_file_if_replacement_exits_before_tray_startup() -> Result<()> {
        let root = tempfile::tempdir()?;
        let destination = root.path().join("wideshift");
        fs::write(&destination, b"previous")?;
        let work = tempfile::tempdir_in(root.path())?;
        let staged = work.path().join("replacement");
        fs::write(&staged, b"new")?;
        let replacement = Replacement {
            work,
            destination: destination.clone(),
            staged,
        };
        let mut child = Command::new(std::env::current_exe()?);
        child.arg("--list").stdout(std::process::Stdio::null());
        assert!(replacement.activate(&mut child).is_err());
        assert_eq!(fs::read(destination)?, b"previous");
        Ok(())
    }

    // Use a disposable copy of this test binary to exercise Windows' running
    // image lock and verify activation at the same path, including spaces.
    #[test]
    fn replaces_a_running_executable_and_relaunches_at_the_same_path() -> Result<()> {
        const STAGE: &str = "WIDESHIFT_RESTART_TEST_STAGE";
        let exe = std::env::current_exe()?;
        let dir = parent(&exe)?;
        let command = |path: &Path, stage: &str| {
            let mut command = Command::new(path);
            command
                .arg("replaces_a_running_executable_and_relaunches_at_the_same_path")
                .env(STAGE, stage)
                .stdout(std::process::Stdio::null());
            command
        };
        match std::env::var(STAGE).as_deref() {
            Ok("replacement") => {
                cleanup();
                fs::write(
                    dir.join("restarted"),
                    exe.file_name().unwrap().as_encoded_bytes(),
                )?;
            }
            Ok("original") => {
                ensure!(
                    exe.ends_with("WideShift Test.exe"),
                    "Expected a disposable test image."
                );
                let work = tempfile::Builder::new().prefix(PREFIX).tempdir_in(dir)?;
                let staged = work.path().join("replacement.exe");
                fs::copy(&exe, &staged)?;
                check_publisher(&staged, &exe)?;
                let replacement = Replacement {
                    work,
                    destination: exe.clone(),
                    staged,
                };
                replacement.activate(&mut command(&exe, "replacement"))?;
            }
            _ => {
                let root = tempfile::tempdir()?;
                let original = root.path().join("WideShift Test.exe");
                fs::copy(&exe, &original)?;
                assert!(command(&original, "original").status()?.success());
                let marker = root.path().join("restarted");
                for _ in 0..200 {
                    if fs::read(&marker).is_ok_and(|v| v == b"WideShift Test.exe") {
                        return Ok(());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                anyhow::bail!("Relaunch did not complete.")
            }
        }
        Ok(())
    }
}
