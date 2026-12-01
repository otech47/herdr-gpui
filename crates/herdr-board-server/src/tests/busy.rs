use super::*;
use crate::http::{dispatch, listen};
use std::{
    io::{self, Read},
    net::TcpStream,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[test]
fn busy_connection_writes_503_without_spawning_a_thread() {
    let (hub, _) = hub(&["local"]);
    let hub = Arc::new(hub);
    let listener = listen(0).unwrap();
    let address = listener.local_addr().unwrap();
    let mut client = TcpStream::connect(address).unwrap();
    let (server_stream, _) = listener.accept().unwrap();

    let open = Arc::new(AtomicUsize::new(2));
    let spawned = AtomicBool::new(false);
    dispatch(server_stream, &hub, &open, 2, |_| {
        spawned.store(true, Ordering::SeqCst);
        Ok(())
    });

    assert!(!spawned.load(Ordering::SeqCst));
    assert_eq!(open.load(Ordering::SeqCst), 2);
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
}

#[test]
fn spawn_failure_decrements_open_count_without_panicking() {
    let (hub, _) = hub(&["local"]);
    let hub = Arc::new(hub);
    let listener = listen(0).unwrap();
    let address = listener.local_addr().unwrap();
    let _client = TcpStream::connect(address).unwrap();
    let (server_stream, _) = listener.accept().unwrap();

    let open = Arc::new(AtomicUsize::new(0));
    dispatch(server_stream, &hub, &open, 2, |_| {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    });

    assert_eq!(open.load(Ordering::SeqCst), 0);
}
