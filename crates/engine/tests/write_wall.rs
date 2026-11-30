//! The write wall (ADR 0019): without the `real-writes` feature, no POST, PUT, PATCH or DELETE leaves for
//! a real host; it's refused before the network is asked. Reads go on, and the pretend world on loopback
//! takes anything.
#![cfg(not(feature = "real-writes"))]

use edunex_engine::http::transport::{
    FailReason, HttpTransport, Method, Network, NetworkError, PRETEND_HOST, Request, Response,
    Transport,
};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// A network that sends nothing: it notes every request it's asked to send and answers 200.
#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Vec<Request>>>);

impl Network for Recorder {
    fn send(&self, request: &Request) -> Result<Response, NetworkError> {
        self.0.lock().unwrap().push(request.clone());
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body: "ok".into(),
            url: request.url.clone(),
        })
    }
}

/// Every real host the app talks to: ITB's (Edunex, SIX, the calendar), Cognisia's API, Edunex's file
/// storage, ntfy, the report relay, GitHub.
const REAL: &[&str] = &[
    "https://edunex.itb.ac.id/api/course/task/answers",
    "https://six.itb.ac.id/app/mahasiswa:18223901/kelas/presensi",
    "https://akademik.itb.ac.id/kalender",
    "https://itb.ac.id/",
    "https://api-edunex.cognisia.id/course/task/answers",
    "https://api-edunex.cognisia.id/blob-storage/sas",
    "https://edunexfixture.blob.core.windows.net/edunex/upload/answer.pdf?sv=2024",
    "https://ntfy.sh/some-topic",
    "https://edunex-plus-relay.edunex-plus.workers.dev/v1/reports",
    "https://api.github.com/repos/pablonification/edunex-plus/issues",
    "https://github.com/pablonification/edunex-plus",
];

const WRITES: &[Method] = &[Method::Post, Method::Put, Method::Patch, Method::Delete];

#[test]
fn writes_to_real_hosts_are_refused_without_being_sent() {
    let network = Recorder::default();
    let transport = HttpTransport::with_network(network.clone(), None);
    for url in REAL {
        for method in WRITES {
            let request = Request::new(*method, *url).body(b"{}".to_vec());
            let error = transport
                .request(&request)
                .expect_err(&format!("{method:?} {url} went through"));
            assert_eq!(error.reason, FailReason::Refused, "{method:?} {url}");
        }
    }
    assert!(
        network.0.lock().unwrap().is_empty(),
        "the network was asked to send a write"
    );
}

#[test]
fn an_unknown_real_host_is_walled_too() {
    let network = Recorder::default();
    let transport = HttpTransport::with_network(network.clone(), None);
    let error = transport
        .request(&Request::new(Method::Post, "https://example.org/form"))
        .unwrap_err();
    assert_eq!(error.reason, FailReason::Refused);
    assert!(network.0.lock().unwrap().is_empty());
}

#[test]
fn reads_go_on_to_real_hosts() {
    let network = Recorder::default();
    let transport = HttpTransport::with_network(network.clone(), None);
    for url in REAL {
        transport.request(&Request::get(*url)).unwrap();
        transport
            .request(&Request::new(Method::Head, *url))
            .unwrap();
    }
    assert_eq!(network.0.lock().unwrap().len(), REAL.len() * 2);
}

#[test]
fn a_write_routed_to_the_pretend_world_goes_through_with_its_host() {
    let network = Recorder::default();
    let transport = HttpTransport::with_network(network.clone(), Some("http://127.0.0.1:4100/"));
    let request = Request::new(
        Method::Post,
        "https://api-edunex.cognisia.id/course/comments?x=1",
    )
    .body(b"{}".to_vec());
    let response = transport.request(&request).unwrap();
    let sent = network.0.lock().unwrap();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url, "http://127.0.0.1:4100/course/comments?x=1");
    assert!(sent[0].headers.contains(&(
        PRETEND_HOST.to_string(),
        "api-edunex.cognisia.id".to_string()
    )));
    // The answer speaks of the site asked for, not the loopback address.
    assert_eq!(
        response.url,
        "https://api-edunex.cognisia.id/course/comments?x=1"
    );
}

/// A pretend server on loopback that answers each request with what it got: method, path, x-pretend-host, body.
fn echo_server() -> (String, std::thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let (mut host, mut length) = (String::new(), 0usize);
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            match name.to_ascii_lowercase().as_str() {
                "x-pretend-host" => host = value.trim().to_string(),
                "content-length" => length = value.trim().parse().unwrap(),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let echo = format!("{} {host} {}", line.trim(), String::from_utf8_lossy(&body));
        let mut stream = stream;
        write!(
            stream,
            "HTTP/1.1 201 Created\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{echo}",
            echo.len()
        )
        .unwrap();
    });
    (base, handle)
}

#[test]
fn a_write_reaches_a_real_loopback_pretend_server() {
    let (base, server) = echo_server();
    let transport = HttpTransport::pretend(&base);
    let request = Request::new(
        Method::Put,
        "https://edunexfixture.blob.core.windows.net/edunex/upload/answer.pdf?sv=1",
    )
    .body(b"bytes".to_vec());
    let response = transport.request(&request).unwrap();
    server.join().unwrap();
    assert_eq!(response.status, 201);
    assert_eq!(
        response.body,
        "PUT /edunex/upload/answer.pdf?sv=1 HTTP/1.1 edunexfixture.blob.core.windows.net bytes"
    );
}
