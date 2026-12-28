//! The loopback HTTP surface: the board, a long poll for the next one, a
//! server-sent stream of every one, and the plan usage a client has read. One
//! short-lived thread per connection.

use crate::{
    Error, Result,
    hub::{Hub, Plan, Published},
};
use serde::Deserialize;
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

const HEAD_LIMIT: usize = 8 * 1024;
const BODY_LIMIT: usize = 64 * 1024;
const HEAD_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const BUSY_WRITE_TIMEOUT: Duration = Duration::from_secs(1);
/// Streams and long polls each hold a thread, so their number is bounded.
const CONNECTION_LIMIT: usize = 64;
const DEFAULT_WAIT: Duration = Duration::from_secs(25);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const HEARTBEAT: Duration = Duration::from_secs(15);

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Request {
    /// The board now, or with `after` the next one past that revision.
    Board {
        after: Option<u64>,
        wait: Duration,
    },
    Events,
    /// Plan usage, in a body of `length` bytes.
    Usage {
        length: usize,
    },
    Refused(Refusal),
}

/// The body of a [`Request::Usage`].
#[derive(Deserialize)]
struct Usage {
    usage: Vec<Plan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    Malformed,
    TooLong,
    /// The request named a host other than this machine's loopback, as a web
    /// page does when it reaches the port through a rebound name.
    ForeignHost,
    Method,
    NotFound,
    Busy,
}

impl Refusal {
    fn status(self) -> &'static str {
        match self {
            Self::Malformed => "400 Bad Request",
            Self::TooLong => "413 Content Too Large",
            Self::ForeignHost => "403 Forbidden",
            Self::Method => "405 Method Not Allowed",
            Self::NotFound => "404 Not Found",
            Self::Busy => "503 Service Unavailable",
        }
    }
}

/// Loopback only: the board carries session titles, and nothing here
/// authenticates a caller.
pub(crate) fn listen(port: u16) -> Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(Error::Listen)
}

struct OpenGuard(Arc<AtomicUsize>);

impl Drop for OpenGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) fn serve(listener: &TcpListener, hub: &Arc<Hub>) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            continue;
        };
        dispatch(stream, hub, &open, CONNECTION_LIMIT, |job| {
            thread::Builder::new()
                .name("herdr-board-http".into())
                .spawn(job)
                .map(|_| ())
        });
    }
}

pub(crate) fn dispatch(
    stream: TcpStream,
    hub: &Arc<Hub>,
    open: &Arc<AtomicUsize>,
    limit: usize,
    spawn: impl FnOnce(Box<dyn FnOnce() + Send>) -> io::Result<()>,
) {
    if open.fetch_add(1, Ordering::AcqRel) >= limit {
        open.fetch_sub(1, Ordering::AcqRel);
        let _ = stream.set_write_timeout(Some(BUSY_WRITE_TIMEOUT));
        let _ = refuse(&stream, Refusal::Busy);
        return;
    }
    let hub = hub.clone();
    let guard = OpenGuard(open.clone());
    let _ = spawn(Box::new(move || {
        let _guard = guard;
        // A client that goes away mid-answer is not an error worth a line.
        let _ = answer(&stream, &hub);
    }));
}

fn answer(stream: &TcpStream, hub: &Hub) -> io::Result<()> {
    stream.set_read_timeout(Some(HEAD_TIMEOUT))?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let Some((head, body)) = read_head(stream) else {
        return refuse(stream, Refusal::Malformed);
    };
    match parse(&head) {
        Request::Board { after: None, .. } => send_board(stream, &hub.current()),
        Request::Board {
            after: Some(after),
            wait,
        } => match hub.newer_than(after, wait) {
            Some(board) => send_board(stream, &board),
            None => send_nothing(stream),
        },
        Request::Events => stream_events(stream, hub),
        Request::Usage { length } => match read_usage(stream, body, length) {
            Some(usage) => {
                hub.set_plans(usage.usage).map_err(io::Error::other)?;
                send_nothing(stream)
            }
            None => refuse(stream, Refusal::Malformed),
        },
        Request::Refused(refusal) => refuse(stream, refusal),
    }
}

/// The head of a request, and the bytes of its body that came with it.
fn read_head(mut stream: &TcpStream) -> Option<(String, Vec<u8>)> {
    let mut head = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        if let Some(end) = head.windows(4).position(|window| window == b"\r\n\r\n") {
            let body = head.split_off(end + 4);
            return Some((String::from_utf8(head).ok()?, body));
        }
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 || head.len() + read > HEAD_LIMIT {
            return None;
        }
        head.extend_from_slice(&chunk[..read]);
    }
}

/// The plan usage in a body of `length` bytes that starts with `body`.
fn read_usage(stream: &TcpStream, mut body: Vec<u8>, length: usize) -> Option<Usage> {
    let left = length.checked_sub(body.len())?;
    stream
        .take(left.try_into().ok()?)
        .read_to_end(&mut body)
        .ok()?;
    // A body cut short is not valid JSON.
    serde_json::from_slice(&body).ok()
}

pub(crate) fn parse(head: &str) -> Request {
    let mut lines = head.split("\r\n");
    let mut line = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(target), Some(_), None) =
        (line.next(), line.next(), line.next(), line.next())
    else {
        return Request::Refused(Refusal::Malformed);
    };
    let headers: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(':')).collect();
    let header = |wanted: &str| {
        let named = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(wanted));
        named.map(|(_, value)| value.trim()).collect::<Vec<_>>()
    };
    if !header("host").into_iter().all(loopback) {
        return Request::Refused(Refusal::ForeignHost);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    match (method, path) {
        ("GET", "/board") => board_request(query),
        ("GET", "/events") => Request::Events,
        // A page on another site could send a POST. A browser asks before a
        // PUT, with an OPTIONS request that is refused here.
        ("PUT", "/usage") => usage_request(&header("content-length")),
        (_, "/board" | "/events" | "/usage") => Request::Refused(Refusal::Method),
        _ => Request::Refused(Refusal::NotFound),
    }
}

fn usage_request(lengths: &[&str]) -> Request {
    let &[length] = lengths else {
        return Request::Refused(Refusal::Malformed);
    };
    match length.parse() {
        Ok(length) if length <= BODY_LIMIT => Request::Usage { length },
        Ok(_) => Request::Refused(Refusal::TooLong),
        Err(_) => Request::Refused(Refusal::Malformed),
    }
}

fn board_request(query: &str) -> Request {
    let mut after = None;
    let mut wait = DEFAULT_WAIT;
    for (name, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
        let Ok(value) = value.parse::<u64>() else {
            return Request::Refused(Refusal::Malformed);
        };
        match name {
            "after" => after = Some(value),
            "wait" => wait = Duration::from_secs(value).min(LONGEST_WAIT),
            _ => {}
        }
    }
    Request::Board { after, wait }
}

fn loopback(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, port)| {
        if port.bytes().all(|byte| byte.is_ascii_digit()) {
            name
        } else {
            host
        }
    });
    name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
}

fn send_board(mut stream: &TcpStream, board: &Published) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        board.json.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(board.json.as_bytes())
}

fn send_nothing(mut stream: &TcpStream) -> io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 204 No Content\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
    )
}

fn stream_events(mut stream: &TcpStream, hub: &Hub) -> io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\
          Connection: close\r\n\r\n",
    )?;
    let mut board = hub.current();
    loop {
        // The JSON is one line: serde_json escapes every line break in a string.
        let event = format!(
            "event: board\nid: {}\ndata: {}\n\n",
            board.revision, board.json
        );
        stream.write_all(event.as_bytes())?;
        stream.flush()?;
        board = loop {
            match hub.newer_than(board.revision, HEARTBEAT) {
                Some(board) => break board,
                // A write is the only way to learn the client has gone.
                None => stream.write_all(b": waiting\n\n")?,
            }
        };
    }
}

fn refuse(mut stream: &TcpStream, refusal: Refusal) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        refusal.status()
    );
    stream.write_all(head.as_bytes())
}
