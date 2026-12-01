//! Handing things to the operating system: a file to the system's own app for its kind (`open-with.ts`), a file
//! shown in the file manager, a web page in the browser. Started detached; the app never waits on them.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

fn spawn(command: &mut Command) -> io::Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

/// A web page the app may hand to the browser: http(s) and mail only, no name or password in it.
pub fn is_web_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("mailto:") {
        return true;
    }
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.contains('@') && !url.chars().any(char::is_control)
}

/// Opens a file in the system's own app for its kind.
pub fn open_with_system(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no such file"));
    }
    open_target(path.as_os_str())
}

/// Opens a web page in the browser; anything but a web link is refused.
pub fn open_url(url: &str) -> io::Result<()> {
    if !is_web_link(url) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a web link",
        ));
    }
    open_target(std::ffi::OsStr::new(url))
}

#[cfg(target_os = "linux")]
fn open_target(target: &std::ffi::OsStr) -> io::Result<()> {
    // Not through a shell: the target is one argument, whatever it holds.
    spawn(Command::new("xdg-open").arg(target))
}

#[cfg(target_os = "macos")]
fn open_target(target: &std::ffi::OsStr) -> io::Result<()> {
    spawn(Command::new("/usr/bin/open").arg(target))
}

#[cfg(windows)]
fn open_target(target: &std::ffi::OsStr) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<u16> = target.encode_wide().chain(Some(0)).collect();
    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    // ShellExecuteW, as Explorer opens a file or a link: no command line, so nothing in the target is parsed.
    let result = unsafe {
        windows_shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "ShellExecuteW answered {}",
            result as isize
        )))
    }
}

#[cfg(windows)]
mod windows_shell {
    #[link(name = "shell32")]
    unsafe extern "system" {
        pub fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut core::ffi::c_void;
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn open_target(_target: &std::ffi::OsStr) -> io::Result<()> {
    Err(io::Error::other("no way to open files on this system"))
}

/// Windows' own "Open with" window for the file, to pick any app (the others have only the system's own app).
#[cfg(windows)]
pub fn choose_app(path: &Path) -> io::Result<()> {
    spawn(
        Command::new("rundll32.exe")
            .arg("shell32.dll,OpenAs_RunDLL")
            .arg(path),
    )
}

/// Shows the file, selected, in the file manager.
pub fn reveal(path: &Path) -> io::Result<()> {
    if !path.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "no such file"));
    }
    reveal_in(path)
}

#[cfg(target_os = "linux")]
fn reveal_in(path: &Path) -> io::Result<()> {
    // The freedesktop file manager interface selects the file (Files, Dolphin, Nemo, Thunar…); without one,
    // the folder opens.
    let uri = file_uri(path);
    let shown = zbus::blocking::Connection::session().and_then(|bus| {
        bus.call_method(
            Some("org.freedesktop.FileManager1"),
            "/org/freedesktop/FileManager1",
            Some("org.freedesktop.FileManager1"),
            "ShowItems",
            &(vec![uri.as_str()], ""),
        )
        .map(|_| ())
    });
    match shown {
        Ok(()) => Ok(()),
        Err(_) => open_target(path.parent().unwrap_or(path).as_os_str()),
    }
}

#[cfg(target_os = "macos")]
fn reveal_in(path: &Path) -> io::Result<()> {
    spawn(Command::new("/usr/bin/open").arg("-R").arg(path))
}

#[cfg(windows)]
fn reveal_in(path: &Path) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Explorer takes "/select," and the path as one argument, quoted as it parses it.
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    spawn(Command::new("explorer.exe").raw_arg(arg))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn reveal_in(_path: &Path) -> io::Result<()> {
    Err(io::Error::other("no file manager on this system"))
}

/// `file://` and the path, each byte outside the safe set escaped.
pub fn file_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::from("file://");
    for byte in text.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}
