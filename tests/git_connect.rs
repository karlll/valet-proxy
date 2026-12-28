//! The relay's HTTP client connects to public addresses only (S13, D45, #38), checked
//! through `send()` with an injected lookup and a listener that must see nothing.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use valet_proxy::git::connect::{self, Lookup, not_public};

const CONNECT: Duration = Duration::from_secs(5);

/// A lookup that answers every name with `ips`.
fn answer(ips: &[&str]) -> Arc<dyn Lookup> {
    let ips: Vec<IpAddr> = ips.iter().map(|a| a.parse().unwrap()).collect();
    Arc::new(move |_: &str| Ok(ips.clone()))
}

/// Whether `listener` gets a connection within a short wait.
async fn connected(listener: &TcpListener) -> bool {
    tokio::time::timeout(Duration::from_millis(300), listener.accept())
        .await
        .is_ok()
}

/// A listener that answers one request with 200, for the cases that must get through.
async fn answering(addr: &str) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(addr).await.unwrap();
    let local = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = s.read(&mut buf).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok")
            .await
            .unwrap();
    });
    (local, task)
}

#[tokio::test]
async fn a_name_resolving_to_a_private_address_is_not_public_and_never_connects() {
    for (bind, resolved) in [("127.0.0.1:0", "127.0.0.1"), ("[::1]:0", "::1")] {
        let listener = match TcpListener::bind(bind).await {
            Ok(l) => l,
            Err(e) if resolved == "::1" => {
                eprintln!("skipping ::1: {e}");
                continue;
            }
            Err(e) => panic!("{e}"),
        };
        let port = listener.local_addr().unwrap().port();
        let client = connect::test_client(CONNECT, answer(&[resolved]), vec![]);
        let err = client
            .get(format!("http://git.test:{port}/o/r/info/refs"))
            .send()
            .await
            .unwrap_err();
        let np = not_public(&err).unwrap_or_else(|| panic!("{resolved}: {err:?}"));
        assert_eq!(np.host, "git.test");
        assert!(
            !connected(&listener).await,
            "{resolved}: a connection was made"
        );
    }
}

#[tokio::test]
async fn a_private_network_address_is_not_public() {
    let client = connect::test_client(CONNECT, answer(&["10.0.0.1"]), vec![]);
    let started = std::time::Instant::now();
    let err = client
        .get("http://git.test/o/r/info/refs")
        .send()
        .await
        .unwrap_err();
    assert_eq!(
        not_public(&err).map(|np| np.host.as_str()),
        Some("git.test")
    );
    // Refused before connecting, not after the connect timeout.
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn a_mixed_answer_connects_to_what_is_left() {
    let (addr, server) = answering("127.0.0.1:0").await;
    // 10.0.0.1 and ::1 are dropped; the one allowed loopback address is used.
    let client = connect::test_client(
        CONNECT,
        answer(&["10.0.0.1", "::1", "127.0.0.1"]),
        vec![addr.ip()],
    );
    let res = client
        .get(format!("http://git.test:{}/o/r/info/refs", addr.port()))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    server.await.unwrap();
}

#[tokio::test]
async fn a_lookup_failure_is_not_not_public() {
    let client = connect::test_client(
        CONNECT,
        Arc::new(|_: &str| Err(std::io::Error::other("no such host"))),
        vec![],
    );
    let err = client.get("http://git.test/").send().await.unwrap_err();
    assert!(not_public(&err).is_none(), "{err:?}");
}

#[tokio::test]
async fn the_real_client_is_https_only() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let err = connect::client(CONNECT)
        .unwrap()
        .get(format!("http://localhost:{port}/"))
        .send()
        .await
        .unwrap_err();
    assert!(err.is_builder(), "{err:?}");
    assert!(!connected(&listener).await);
}

#[tokio::test]
async fn the_real_client_refuses_localhost() {
    // The system resolver answers localhost with loopback, which is dropped.
    let err = connect::client(CONNECT)
        .unwrap()
        .get("https://localhost/")
        .send()
        .await
        .unwrap_err();
    assert_eq!(
        not_public(&err).map(|np| np.host.as_str()),
        Some("localhost")
    );
}
