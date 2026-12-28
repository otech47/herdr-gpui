use super::{
    http::{get, served},
    *,
};
use crate::http::{Refusal, Request, parse};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
};

#[test]
fn plan_usage_needs_a_length_that_fits() {
    let put = |header: &str| parse(&format!("PUT /usage HTTP/1.1\r\n{header}\r\n\r\n"));
    assert_eq!(put("content-length: 12"), Request::Usage { length: 12 });
    for (header, refusal) in [
        ("Content-Length: 65537", Refusal::TooLong),
        ("Content-Length: -1", Refusal::Malformed),
        ("Transfer-Encoding: chunked", Refusal::Malformed),
        ("Host: board.example", Refusal::ForeignHost),
    ] {
        assert_eq!(put(header), Request::Refused(refusal), "{header}");
    }
    for head in [get("/usage"), "PUT /board HTTP/1.1\r\n\r\n".to_owned()] {
        assert_eq!(parse(&head), Request::Refused(Refusal::Method), "{head}");
    }
}

/// The status line that answers a `PUT /usage` of `body`.
fn put(address: SocketAddr, body: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    let length = body.len();
    write!(
        stream,
        "PUT /usage HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {length}\r\n\r\n"
    )
    .unwrap();
    // The body can arrive in pieces, after the head.
    let (first, second) = body.split_at(length / 2);
    for piece in [first, second] {
        stream.write_all(piece.as_bytes()).unwrap();
        stream.flush().unwrap();
    }
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.lines().next().unwrap().to_owned()
}

#[test]
fn a_used_up_plan_marks_the_waiting_tabs_of_its_agent_and_device() {
    let (hub, devices) = hub(&["local", "ssh:box"]);
    let tabs = [
        ("codex", "idle", 1),
        ("claude", "idle", 2),
        ("codex", "working", 3),
    ];
    for device in &devices {
        report(&hub, device, agents(&tabs));
    }
    let hub = Arc::new(hub);
    let address = served(&hub);
    let send = |weekly: f64, resets_at: Value| {
        let windows = json!([
            {"kind": "session", "label": "Session", "used": 12.5, "resets_at": null},
            {"kind": "week", "label": "Week", "used": weekly, "resets_at": resets_at},
        ]);
        let body = json!({ "usage": [
            {"device_id": "ssh:box", "agent": "codex", "name": "Codex", "windows": windows},
            {"device_id": "ssh:box", "agent": "claude", "name": "Claude", "windows": windows},
            {"device_id": "ssh:gone", "agent": "codex", "name": "Codex", "windows": windows},
        ]});
        put(address, &body.to_string())
    };
    let ahead = json!(4_102_444_800_u64);
    let past = json!(1_000_000_000);
    let plain = ["idle", "idle", "working"];
    for (weekly, resets_at, expected) in [
        (100., ahead.clone(), ["limited", "idle", "working"]),
        (99., ahead.clone(), plain),
        (100., Value::Null, ["limited", "idle", "working"]),
        (100., past, plain),
        (100., ahead, ["limited", "idle", "working"]),
    ] {
        let sent = format!("{weekly} until {resets_at}");
        assert_eq!(send(weekly, resets_at), "HTTP/1.1 204 No Content", "{sent}");
        assert_eq!(states(&hub, 0), plain, "{sent}");
        assert_eq!(states(&hub, 1), expected, "{sent}");
    }

    let rows = board(&hub.current().json).usage;
    let rows: Vec<_> = rows
        .iter()
        .map(|row| (&*row.device_id, &*row.agent, row.limited))
        .collect();
    let expected = [("ssh:box", "codex", true), ("ssh:box", "claude", true)];
    assert_eq!(rows, expected);

    // A body that is not plan usage changes nothing.
    let revision = hub.current().revision;
    assert_eq!(put(address, "{\"usage\": 3}"), "HTTP/1.1 400 Bad Request");
    assert_eq!(hub.current().revision, revision);
}
