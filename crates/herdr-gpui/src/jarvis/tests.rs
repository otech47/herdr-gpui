#![allow(clippy::unwrap_used)]

use super::*;
use std::{
    cell::Cell,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
};

fn request(id: &str, group: &str, updated: f64, tabs: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "id": id, "title": id, "group": group, "line": "said", "unread": group == "unread",
        "updated": updated, "where": {"host": "studio", "host_name": "Studio", "space": "projects"},
        "waiting": null, "proposals": 0,
        "sessions": tabs.iter().map(|tab| serde_json::json!({
            "session": format!("studio:{tab}"), "host": "studio", "workspace_id": "w0",
            "workspace": "projects", "tab_id": tab, "pane_id": "p", "title": "", "state": "idle",
        })).collect::<Vec<_>>(),
    })
}

fn list(requests: Vec<serde_json::Value>) -> List {
    serde_json::from_value(serde_json::json!({ "observed_at": 1, "requests": requests })).unwrap()
}

#[test]
fn a_tab_shows_what_needs_the_user_then_the_latest_request() {
    let list = list(vec![
        request("old", "done", 1., &["t1", "t2"]),
        request("new", "done", 2., &["t1"]),
        request("asks", "needs_you", 0., &["t2"]),
        request("other", "someday", 9., &[]),
    ]);
    let of = |tab| {
        list.of_tab("studio", tab)
            .map(|request| request.id.as_str())
    };
    assert_eq!(of("t1"), Some("new"));
    assert_eq!(of("t2"), Some("asks"));
    assert_eq!(of("t3"), None);
    assert!(list.of_tab("mini", "t1").is_none());
    assert_eq!(list.requests[3].group, Group::Done);
}

#[test]
fn a_tab_is_filed_by_its_pane_and_an_older_server_files_none() {
    assert!(list(vec![]).filed("studio", "t1", None).is_none());
    let tab = |tab: &str, pane: &str, project: &str| {
        serde_json::json!({"host": "studio", "tab_id": tab, "pane_id": pane,
            "project": project, "task": "pump"})
    };
    let list: List = serde_json::from_value(serde_json::json!({"requests": [], "tabs": [
        tab("t1", "p1", "orchard"), tab("t1", "p2", "harbor")]}))
    .unwrap();
    let of = |host, id, pane| {
        list.filed(host, id, pane)
            .map(|filed| (filed.project.as_str(), filed.task.as_str()))
    };
    assert_eq!(of("studio", "t1", Some("p2")), Some(("harbor", "pump")));
    assert_eq!(of("studio", "t1", Some("p3")), Some(("orchard", "pump")));
    assert_eq!(of("studio", "t1", None), Some(("orchard", "pump")));
    assert_eq!(of("studio", "t2", None), None);
    assert_eq!(of("mini", "t1", Some("p1")), None);
}

#[test]
fn an_answer_calls_until_it_is_days_old_and_a_question_until_it_is_answered() {
    let now = UNIX_EPOCH + OLD * 2;
    let recent = (OLD * 2).as_secs_f64() - 60.;
    let calls = |requests| list(requests).calls(now);
    assert_eq!(calls(vec![request("a", "needs_you", 1., &[])]), None);
    let mut waits = request("a", "needs_you", 1., &[]);
    waits["waiting"] = serde_json::json!({"session": "studio:t2", "question": "Which?"});
    let answered = request("b", "unread", recent, &[]);
    assert_eq!(calls(vec![answered.clone(), waits]), Some(Group::NeedsYou));
    assert_eq!(calls(vec![answered]), Some(Group::Unread));
    assert_eq!(calls(vec![request("c", "running", recent, &[])]), None);
}

/// Answers each connection with the next status and body, and returns what
/// was asked: the request line and the client header.
pub(crate) fn serve(answers: Vec<(u16, String)>) -> (Url, thread::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let served = thread::spawn(move || {
        answers
            .into_iter()
            .map(|(status, body)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut asked = String::new();
                reader.read_line(&mut asked).unwrap();
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim().to_ascii_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("content-length: ") {
                        length = value.parse().unwrap();
                    }
                    if line.starts_with("x-jarvis-client") {
                        asked.push_str(&line);
                    }
                }
                let mut sent = vec![0; length];
                reader.read_exact(&mut sent).unwrap();
                write!(
                    stream,
                    "HTTP/1.1 {status} x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                asked
            })
            .collect()
    });
    (url, served)
}

#[test]
fn a_standby_server_is_passed_over_and_the_one_that_answered_is_asked_first() {
    let body = serde_json::json!({"requests": [request("a", "unread", 1., &[])], "devices": [
        {"id": "studio", "name": "Studio", "machine": "oz"}]})
    .to_string();
    let (standby, refused) = serve(vec![(503, "{}".into())]);
    let (home, served) = serve(vec![(200, body.clone()), (200, body)]);
    let mut server = Server::new(vec![standby, home.clone()]);
    let list = server.list().unwrap();
    assert_eq!(list.base, Some(home.clone()));
    assert_eq!(list.requests[0].group, Group::Unread);
    assert_eq!(list.devices[0].machine, "oz");
    server.list().unwrap();
    assert_eq!(refused.join().unwrap().len(), 1);
    assert_eq!(
        served.join().unwrap(),
        [
            "GET /v1/requests HTTP/1.1\r\nx-jarvis-client: herdr",
            "GET /v1/requests HTTP/1.1\r\nx-jarvis-client: herdr",
        ]
    );
}

#[test]
fn an_unreadable_answer_is_an_error() {
    let (home, _served) = serve(vec![(200, "not json".into())]);
    let error = Server::new(vec![home]).list().unwrap_err();
    assert!(matches!(error, Error::JarvisAnswer(_)), "{error}");
}

type Fake = (mpsc::SyncSender<Result<List>>, mpsc::Receiver<Duration>);
type Fakes = Rc<RefCell<Vec<Fake>>>;

/// Two windows on one hub whose worker the test plays.
fn windows() -> (Jarvis, Jarvis, Fakes, Rc<Cell<usize>>) {
    let fakes = Fakes::default();
    let started = Rc::new(Cell::new(0));
    let (made, count) = (fakes.clone(), started.clone());
    let hub = Rc::new(RefCell::new(Hub::with_spawner(move |_, pace| {
        count.set(count.get() + 1);
        let (sender, results) = mpsc::sync_channel(4);
        let (paces, received) = mpsc::channel();
        paces.send(pace).unwrap();
        made.borrow_mut().push((sender, received));
        Some(Worker { paces, results })
    })));
    (
        Jarvis::from_hub(hub.clone()),
        Jarvis::from_hub(hub),
        fakes,
        started,
    )
}

#[test]
fn windows_share_one_reader_and_one_switch_which_sets_its_pace() {
    let (mut first, mut second, fakes, started) = windows();
    let urls = [Url::parse("http://a.example").unwrap()];
    assert!(!first.poll(&[]));
    assert_eq!(started.get(), 0);
    assert!(first.poll(&urls) && second.poll(&urls));
    assert_eq!(started.get(), 1);
    let pace = |index: usize| fakes.borrow()[index].1.try_iter().last();
    assert_eq!(pace(0), Some(HIDDEN_INTERVAL));
    let answer = list(vec![request("a", "unread", 1., &[])]);
    fakes.borrow()[0].0.send(Ok(answer.clone())).unwrap();
    assert!(first.poll(&urls) && second.poll(&urls));
    fakes.borrow()[0].0.send(Ok(answer)).unwrap();
    assert!(!first.poll(&urls), "the same list changes nothing");

    first.show(true);
    assert!(second.shown());
    assert!(second.poll(&urls), "the other window draws the panel too");
    assert_eq!(pace(0), Some(INTERVAL));
    second.restore(false);
    assert!(first.shown(), "a saved switch does not undo the user's");

    drop(first);
    assert_eq!(pace(0), None);
    let ended = |index: usize| {
        let result = Err(Error::JarvisUnset);
        fakes.borrow()[index].0.send(result).is_err()
    };
    assert!(!ended(0));
    assert!(second.poll(&[]) && second.list().is_none());
    assert!(ended(0));
    second.poll(&urls);
    second.poll(&[Url::parse("http://b.example").unwrap()]);
    assert_eq!(started.get(), 3, "a new address restarts the reader");
    assert_eq!(pace(2), Some(INTERVAL));
}

#[test]
fn a_silent_server_keeps_the_last_list() {
    let (mut window, _other, fakes, _) = windows();
    let urls = [Url::parse("http://a.example").unwrap()];
    window.poll(&urls);
    let send = |result| fakes.borrow()[0].0.send(result).unwrap();
    send(Ok(list(vec![request("a", "unread", 1., &[])])));
    send(Err(Error::JarvisUnset));
    assert!(window.poll(&urls));
    let reading = window.reading().unwrap();
    assert!(reading.failed && reading.list.is_some());
    send(Err(Error::JarvisUnset));
    assert!(!window.poll(&urls));
    send(Ok(list(vec![request("a", "unread", 1., &[])])));
    assert!(window.poll(&urls));
    assert!(!window.reading().unwrap().failed);
}
