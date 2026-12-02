//! Starting with the computer, quietly into the tray (`--hidden`). Electron's app doesn't offer it; this is the
//! OS side for when Settings does, off until the Student turns it on.
//!
//! - Linux: `~/.config/autostart/edunex-plus.desktop` (the XDG autostart spec).
//! - macOS: `~/Library/LaunchAgents/id.edunexplus.desktop.plist` (a login item launchd starts).
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Edunex Plus`.

use std::io;
use std::path::{Path, PathBuf};

/// The argument the app starts with at login: no window, only the tray.
pub const HIDDEN: &str = "--hidden";

/// Where Linux keeps the entry (`$XDG_CONFIG_HOME/autostart`).
pub fn linux_entry(config_home: &Path) -> PathBuf {
    config_home.join("autostart").join("edunex-plus.desktop")
}

/// The autostart entry's text for `exe`.
pub fn desktop_entry(exe: &Path) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Edunex Plus\nExec=\"{}\" {HIDDEN}\nIcon=edunex-plus\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n",
        exe.display()
    )
}

/// The LaunchAgent's text for `exe`.
pub fn launch_agent(exe: &Path) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>id.edunexplus.desktop</string><key>ProgramArguments</key><array><string>{}</string><string>{HIDDEN}</string></array><key>RunAtLoad</key><true/></dict></plist>\n",
        exe.display()
            .to_string()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
    )
}

#[cfg(target_os = "linux")]
fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// Turns starting with the computer on or off for this user.
pub fn set(on: bool) -> io::Result<()> {
    let exe = std::env::current_exe()?;
    // An AppImage runs from a temporary mount: the entry names the AppImage itself.
    let exe = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .unwrap_or(exe);
    set_for(&exe, on)
}

#[cfg(target_os = "linux")]
fn set_for(exe: &Path, on: bool) -> io::Result<()> {
    let entry = linux_entry(&config_home().ok_or_else(|| io::Error::other("no config folder"))?);
    if on {
        std::fs::create_dir_all(entry.parent().expect("a folder"))?;
        std::fs::write(&entry, desktop_entry(exe))
    } else {
        match std::fs::remove_file(&entry) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(target_os = "macos")]
fn set_for(exe: &Path, on: bool) -> io::Result<()> {
    let home = std::env::var_os("HOME").ok_or_else(|| io::Error::other("no home"))?;
    let agent = PathBuf::from(home).join("Library/LaunchAgents/id.edunexplus.desktop.plist");
    if on {
        std::fs::create_dir_all(agent.parent().expect("a folder"))?;
        std::fs::write(&agent, launch_agent(exe))
    } else {
        match std::fs::remove_file(&agent) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }
}

#[cfg(windows)]
fn set_for(exe: &Path, on: bool) -> io::Result<()> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    let mut command = std::process::Command::new("reg.exe");
    if on {
        command.args(["add", key, "/v", "Edunex Plus", "/t", "REG_SZ", "/f", "/d"]);
        command.arg(format!("\"{}\" {HIDDEN}", exe.display()));
    } else {
        command.args(["delete", key, "/v", "Edunex Plus", "/f"]);
    }
    let status = command.status()?;
    if status.success() || !on {
        Ok(())
    } else {
        Err(io::Error::other("reg.exe refused"))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn set_for(_exe: &Path, _on: bool) -> io::Result<()> {
    Err(io::Error::other("no autostart on this system"))
}

/// Whether the app starts with the computer now.
pub fn is_on() -> bool {
    #[cfg(target_os = "linux")]
    {
        config_home().is_some_and(|c| linux_entry(&c).is_file())
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var_os("HOME").is_some_and(|h| {
            PathBuf::from(h)
                .join("Library/LaunchAgents/id.edunexplus.desktop.plist")
                .is_file()
        })
    }
    #[cfg(windows)]
    {
        std::process::Command::new("reg.exe")
            .args([
                "query",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
                "/v",
                "Edunex Plus",
            ])
            .output()
            .is_ok_and(|o| o.status.success())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        false
    }
}
