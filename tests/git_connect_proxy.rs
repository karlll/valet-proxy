//! `HTTPS_PROXY` and `HTTP_PROXY` have no effect on the relay's client (D45, #38).
//! Alone in its own test binary, because it sets environment variables.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use valet_proxy::git::connect;

#[tokio::test]
async fn proxy_variables_are_ignored() {
    let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_url = format!("http://{}", proxy.local_addr().unwrap());
    // SAFETY: the only test in this binary, set before any other thread reads them.
    unsafe {
        for var in [
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
        ] {
            std::env::set_var(var, &proxy_url);
        }
        std::env::remove_var("NO_PROXY");
        std::env::remove_var("no_proxy");
    }

    let host = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = host.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut s, _) = host.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = s.read(&mut buf).await;
        s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
    });

    let loopback: IpAddr = "127.0.0.1".parse().unwrap();
    let client = connect::test_client(
        Duration::from_secs(5),
        Arc::new(move |_: &str| Ok(vec![loopback])),
        vec![loopback],
    );
    // Bounded, so that a request stuck at the proxy fails instead of hanging.
    let res = client
        .get(format!("http://git.test:{}/o/r/info/refs", addr.port()))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .expect("the host answers directly, not through the proxy");
    assert_eq!(res.status(), 200);
    server.await.unwrap();
    let to_proxy = tokio::time::timeout(Duration::from_millis(300), proxy.accept()).await;
    assert!(to_proxy.is_err(), "a connection went to the proxy");
}
