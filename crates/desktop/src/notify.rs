//! The OS's notifications for the engine's alerts. Behind [`Notifier`], so tests count what would show.
//!
//! Linux: `org.freedesktop.Notifications` on the session bus, through `zbus` (which the keyring's Secret
//! Service store already brings in). One D-Bus connection, made on first use, on a thread of its own: a
//! notification never waits on the engine, and the engine never waits on the bus. Elsewhere: not yet (macOS
//! and Windows come with the OS round); a notice there only goes to the log.

use edunex_core::models::Lang;
use edunex_engine::alerts::{AlertNotice, translate_text};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};

/// Shows one notification.
pub trait Notifier: Send + Sync {
    fn show(&self, title: &str, body: &str);
}

/// A notice's words in the Student's language (Bahasa Indonesia until settings say).
pub fn notice_text(notice: &AlertNotice, lang: Option<Lang>) -> (String, String) {
    let lang = match lang {
        Some(Lang::En) => edunex_core::Lang::En,
        _ => edunex_core::Lang::Id,
    };
    let title = translate_text(lang, &notice.title);
    let body = notice
        .body
        .as_ref()
        .map(|b| translate_text(lang, b))
        .unwrap_or_default();
    (title, body)
}

/// Notifications that only go to stderr: where the OS's aren't wired yet, and in the demo.
pub struct LogNotifier;

impl Notifier for LogNotifier {
    fn show(&self, title: &str, body: &str) {
        eprintln!("notification: {title} — {body}");
    }
}

/// The OS's notifications.
pub fn system() -> Arc<dyn Notifier> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(DbusNotifier::new())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Arc::new(LogNotifier)
    }
}

/// `org.freedesktop.Notifications.Notify`, from a thread that owns the connection.
#[cfg(target_os = "linux")]
pub struct DbusNotifier {
    send: Mutex<Sender<(String, String)>>,
}

#[cfg(target_os = "linux")]
impl DbusNotifier {
    pub fn new() -> Self {
        let (send, receive) = channel::<(String, String)>();
        std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || {
                let mut connection = None;
                for (title, body) in receive {
                    if connection.is_none() {
                        connection = zbus::blocking::Connection::session()
                            .map_err(|e| eprintln!("notifications: no session bus ({e})"))
                            .ok();
                    }
                    let Some(bus) = &connection else {
                        eprintln!("notification: {title} — {body}");
                        continue;
                    };
                    if let Err(error) = notify(bus, &title, &body) {
                        eprintln!("notifications: {error}");
                    }
                }
            })
            .expect("a thread");
        Self {
            send: Mutex::new(send),
        }
    }
}

#[cfg(target_os = "linux")]
impl Default for DbusNotifier {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "linux")]
impl Notifier for DbusNotifier {
    fn show(&self, title: &str, body: &str) {
        let _ = self
            .send
            .lock()
            .map(|send| send.send((title.to_string(), body.to_string())));
    }
}

#[cfg(target_os = "linux")]
fn notify(bus: &zbus::blocking::Connection, title: &str, body: &str) -> zbus::Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let actions: Vec<&str> = Vec::new();
    bus.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        // app name, replaces id, icon, summary, body, actions, hints, timeout (-1: the server's).
        &("Edunex Plus", 0u32, "", title, body, actions, hints, -1i32),
    )?;
    Ok(())
}

/// Every notification asked for, kept for a test to look at.
#[derive(Default)]
pub struct Recorded(pub Mutex<Vec<(String, String)>>);

impl Notifier for Recorded {
    fn show(&self, title: &str, body: &str) {
        self.0
            .lock()
            .expect("recorded")
            .push((title.to_string(), body.to_string()));
    }
}
