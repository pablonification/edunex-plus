//! One copy at a time (`app.requestSingleInstanceLock` and `second-instance` in Electron): the first copy listens
//! on a loopback port and writes it, with a random token, in a file only this user can read; a second launch
//! finds it, hands over its arguments (a link into the app) and quits, and the first shows its window.
//!
//! Loopback and std only, the same on every system. The token keeps any other program on the computer from
//! poking the window; a stale file (a copy that crashed) is taken over.

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FILE: &str = "instance";

/// What a second launch asked of the running copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub args: Vec<String>,
}

/// The first copy's side.
pub struct Primary {
    file: PathBuf,
    token: String,
}

/// Either this is the only copy, or the running one was told and this one should quit.
pub enum Start {
    Primary(Primary),
    Told,
}

fn token() -> String {
    let mut bytes = [0u8; 16];
    if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).is_err() {
        // No randomness: the time and pid, still never written anywhere but this user's file.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes.copy_from_slice(&(now ^ u128::from(std::process::id())).to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn write_private(path: &Path, text: &str) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

/// Tells the running copy, if there is one (its file names a port that answers with its token).
fn tell(file: &Path, args: &[String]) -> bool {
    let Ok(text) = fs::read_to_string(file) else {
        return false;
    };
    let mut lines = text.lines();
    let (Some(port), Some(token)) = (
        lines.next().and_then(|p| p.parse::<u16>().ok()),
        lines.next(),
    ) else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(500),
    ) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let message = serde_json::json!({ "token": token, "args": args }).to_string();
    if writeln!(stream, "{message}").is_err() {
        return false;
    }
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer.trim() == "ok"
}

/// Becomes the one copy, or tells the one running (`args`: this launch's, a link among them) and says so.
/// `heard` gets each later launch's arguments, on a thread of its own.
pub fn start(
    dir: &Path,
    args: &[String],
    heard: impl Fn(Asked) + Send + 'static,
) -> io::Result<Start> {
    fs::create_dir_all(dir)?;
    let file = dir.join(FILE);
    if tell(&file, args) {
        return Ok(Start::Told);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let token = token();
    write_private(&file, &format!("{port}\n{token}\n"))?;
    let expected = token.clone();
    std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut line = String::new();
                let mut reader = BufReader::new(&stream);
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
                    continue;
                };
                if message["token"].as_str() != Some(expected.as_str()) {
                    continue;
                }
                let args = message["args"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = (&stream).write_all(b"ok\n");
                heard(Asked { args });
            }
        })?;
    Ok(Start::Primary(Primary { file, token }))
}

impl Drop for Primary {
    fn drop(&mut self) {
        // Only this copy's own file: a later copy may have taken over.
        if fs::read_to_string(&self.file)
            .is_ok_and(|t| t.lines().nth(1) == Some(self.token.as_str()))
        {
            let _ = fs::remove_file(&self.file);
        }
    }
}
