//! Where git may connect (S13, D45): the relay's own HTTP client, whose resolver drops
//! every address that is not public.
//!
//! The check is on the addresses the connection is made to, not on the name before the
//! request, so a DNS answer cannot change between check and use. An IP address written
//! in the URL never reaches the resolver (hyper-util connects to it directly), which is
//! why `[git].hosts` admits names only (plan choice 3).
//!
//! The client has no proxy from the environment, follows no redirects (S14 is decided
//! by the relay) and does not decompress, so bodies pass as sent. It is not the
//! inference client, and never sees the OpenRouter key (S15).

use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// A name resolved to no public address: every address it had was dropped. Found in
/// the error chain of a failed `send()` with [`not_public`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{host} has no public address")]
pub struct NotPublic {
    /// The name as it was resolved, without a port.
    pub host: String,
}

/// The `NotPublic` in `err`'s chain of sources, if the request failed for that.
pub fn not_public<'a>(err: &'a (dyn std::error::Error + 'static)) -> Option<&'a NotPublic> {
    let mut e = Some(err);
    while let Some(cur) = e {
        if let Some(np) = cur.downcast_ref::<NotPublic>() {
            return Some(np);
        }
        e = cur.source();
    }
    None
}

/// The future a [`Lookup`] returns.
pub type LookupFuture = Pin<Box<dyn Future<Output = io::Result<Vec<IpAddr>>> + Send>>;

/// Name resolution before the filter: the system's, or a fixed answer in tests.
pub trait Lookup: Send + Sync + 'static {
    fn lookup(&self, host: &str) -> LookupFuture;
}

/// The system resolver (`getaddrinfo`, on tokio's blocking pool).
#[derive(Debug, Clone, Copy, Default)]
pub struct System;

impl Lookup for System {
    fn lookup(&self, host: &str) -> LookupFuture {
        let host = host.to_owned();
        Box::pin(async move {
            Ok(tokio::net::lookup_host((host.as_str(), 0))
                .await?
                .map(|a| a.ip())
                .collect())
        })
    }
}

/// A fixed answer, for tests: `host -> result`.
impl<F> Lookup for F
where
    F: Fn(&str) -> io::Result<Vec<IpAddr>> + Send + Sync + 'static,
{
    fn lookup(&self, host: &str) -> LookupFuture {
        let answer = self(host);
        Box::pin(async move { answer })
    }
}

/// The resolver given to `reqwest`: resolves with `lookup`, then keeps the public
/// addresses, in the order the lookup gave them.
#[derive(Clone)]
pub struct PublicOnly {
    lookup: Arc<dyn Lookup>,
    /// Addresses let through although not public. Empty, except in tests.
    test_allow: Vec<IpAddr>,
}

impl PublicOnly {
    pub fn new(lookup: Arc<dyn Lookup>) -> PublicOnly {
        PublicOnly {
            lookup,
            test_allow: Vec::new(),
        }
    }

    /// What `name` may be connected to; `Err(NotPublic)` if nothing is left.
    pub async fn resolve_public(&self, name: &str) -> Result<Vec<IpAddr>, ResolveError> {
        let found = self.lookup.lookup(name).await?;
        let kept: Vec<IpAddr> = found
            .into_iter()
            .filter(|ip| is_public(*ip) || self.test_allow.contains(ip))
            .collect();
        if kept.is_empty() {
            return Err(NotPublic {
                host: name.to_owned(),
            }
            .into());
        }
        Ok(kept)
    }
}

/// Why resolving failed: the lookup itself, or nothing public in its answer.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error(transparent)]
    Lookup(#[from] io::Error),
    #[error(transparent)]
    NotPublic(#[from] NotPublic),
}

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let this = self.clone();
        Box::pin(async move {
            let ips = match this.resolve_public(name.as_str()).await {
                Ok(ips) => ips,
                // Boxed as itself, so `not_public` finds it with `downcast_ref`.
                Err(ResolveError::NotPublic(np)) => return Err(np.into()),
                Err(ResolveError::Lookup(e)) => return Err(e.into()),
            };
            // Port 0: reqwest puts in the URL's port, or the scheme's.
            let addrs: Addrs = Box::new(ips.into_iter().map(|ip| SocketAddr::new(ip, 0)));
            Ok(addrs)
        })
    }
}

/// The relay's HTTP client: the system resolver behind [`PublicOnly`], `https:` only.
/// Fails like [`crate::upstream::client`] when TLS cannot be set up (#46).
pub fn client(connect_timeout: Duration) -> Result<reqwest::Client, String> {
    builder(connect_timeout, PublicOnly::new(Arc::new(System)))
        .https_only(true)
        .build()
        .map_err(|e| crate::upstream::tls_setup_error(&e))
}

/// A client for tests: `lookup` instead of the system's, `allow` let through although
/// not public, and `http:` allowed, so that a test host on loopback can be reached.
/// `main.rs` never calls this.
#[doc(hidden)]
pub fn test_client(
    connect_timeout: Duration,
    lookup: Arc<dyn Lookup>,
    allow: Vec<IpAddr>,
) -> reqwest::Client {
    let resolver = PublicOnly {
        lookup,
        test_allow: allow,
    };
    builder(connect_timeout, resolver)
        .build()
        .expect("TLS backend initializes")
}

/// What both clients share: no proxy from `HTTP(S)_PROXY`, no redirects, no
/// decompression (none of reqwest's compression features is enabled).
fn builder(connect_timeout: Duration, resolver: PublicOnly) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .connect_timeout(connect_timeout)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .dns_resolver(Arc::new(resolver))
}

/// Whether git may connect to `ip` (S13): not unspecified, loopback, private,
/// link-local, shared (`100.64.0.0/10`), IETF protocol assignments (`192.0.0.0/24`),
/// documentation, benchmarking, multicast, broadcast or reserved (`240.0.0.0/4`); for
/// IPv6 also unique local and the deprecated site-local and IPv4-compatible ranges. An
/// IPv4 address carried in an IPv6 one (mapped, NAT64, 6to4) is judged as IPv4;
/// Teredo, whose IPv4 address is hidden, is refused.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let refused = a == 0                                    // 0.0.0.0/8, "this network"
        || a == 10                                          // private
        || a == 127                                         // loopback
        || (a == 100 && (64..=127).contains(&b))            // 100.64.0.0/10, shared
        || (a == 169 && b == 254)                           // link-local
        || (a == 172 && (16..=31).contains(&b))             // private
        || (a == 192 && b == 0 && c == 0)                   // 192.0.0.0/24, IETF
        || (a == 192 && b == 0 && c == 2)                   // documentation
        || (a == 192 && b == 168)                           // private
        || (a == 198 && (18..=19).contains(&b))             // benchmarking
        || (a == 198 && b == 51 && c == 100)                // documentation
        || (a == 203 && b == 0 && c == 113)                 // documentation
        || a >= 224; // multicast 224/4, reserved 240/4, broadcast
    !refused
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // IPv4-mapped, ::ffff:a.b.c.d
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    // NAT64, 64:ff9b::a.b.c.d (RFC 6052)
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return is_public_v4(v4_in(s[6], s[7]));
    }
    // 6to4, 2002:aabb:ccdd::/48
    if s[0] == 0x2002 {
        return is_public_v4(v4_in(s[1], s[2]));
    }
    let refused = s[..6] == [0; 6]                          // ::/96: ::, ::1, IPv4-compatible
        || s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1      // 64:ff9b:1::/48, local NAT64
        || s[0] & 0xfe00 == 0xfc00                          // fc00::/7, unique local
        || s[0] & 0xffc0 == 0xfe80                          // fe80::/10, link-local
        || s[0] & 0xffc0 == 0xfec0                          // fec0::/10, site-local
        || s[0] & 0xff00 == 0xff00                          // ff00::/8, multicast
        || (s[0] == 0x2001 && s[1] == 0)                    // 2001::/32, Teredo
        || (s[0] == 0x2001 && s[1] == 0x2 && s[2] == 0)     // 2001:2::/48, benchmarking
        || (s[0] == 0x2001 && s[1] == 0xdb8)                // 2001:db8::/32, documentation
        || (s[0] == 0x3fff && s[1] & 0xf000 == 0)           // 3fff::/20, documentation
        || (s[0] == 0x100 && s[1..4] == [0; 3]); // 100::/64, discard
    !refused
}

fn v4_in(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public(s: &str) -> bool {
        is_public(s.parse().unwrap_or_else(|_| panic!("{s} is an address")))
    }

    /// Both ends of every refused range, and the first address outside each end.
    #[test]
    fn refused_ipv4_ranges_and_their_ends() {
        for (first, last, before, after) in [
            ("0.0.0.0", "0.255.255.255", None, Some("1.0.0.0")),
            (
                "10.0.0.0",
                "10.255.255.255",
                Some("9.255.255.255"),
                Some("11.0.0.0"),
            ),
            (
                "100.64.0.0",
                "100.127.255.255",
                Some("100.63.255.255"),
                Some("100.128.0.0"),
            ),
            (
                "127.0.0.0",
                "127.255.255.255",
                Some("126.255.255.255"),
                Some("128.0.0.0"),
            ),
            (
                "169.254.0.0",
                "169.254.255.255",
                Some("169.253.255.255"),
                Some("169.255.0.0"),
            ),
            (
                "172.16.0.0",
                "172.31.255.255",
                Some("172.15.255.255"),
                Some("172.32.0.0"),
            ),
            (
                "192.0.0.0",
                "192.0.0.255",
                Some("191.255.255.255"),
                Some("192.0.1.0"),
            ),
            (
                "192.0.2.0",
                "192.0.2.255",
                Some("192.0.1.255"),
                Some("192.0.3.0"),
            ),
            (
                "192.168.0.0",
                "192.168.255.255",
                Some("192.167.255.255"),
                Some("192.169.0.0"),
            ),
            (
                "198.18.0.0",
                "198.19.255.255",
                Some("198.17.255.255"),
                Some("198.20.0.0"),
            ),
            (
                "198.51.100.0",
                "198.51.100.255",
                Some("198.51.99.255"),
                Some("198.51.101.0"),
            ),
            (
                "203.0.113.0",
                "203.0.113.255",
                Some("203.0.112.255"),
                Some("203.0.114.0"),
            ),
            (
                "224.0.0.0",
                "239.255.255.255",
                Some("223.255.255.255"),
                None,
            ),
            ("240.0.0.0", "255.255.255.254", None, None),
            ("255.255.255.255", "255.255.255.255", None, None),
        ] {
            assert!(!public(first), "{first}");
            assert!(!public(last), "{last}");
            for outside in [before, after].into_iter().flatten() {
                assert!(public(outside), "{outside}, outside {first}–{last}");
            }
        }
    }

    #[test]
    fn public_ipv4() {
        for a in [
            "1.1.1.1",
            "8.8.8.8",
            "140.82.121.3",
            "185.199.108.153",
            "223.255.255.255",
        ] {
            assert!(public(a), "{a}");
        }
    }

    #[test]
    fn refused_ipv6_ranges_and_their_ends() {
        for (first, last) in [
            ("::", "::"),
            ("::1", "::1"),
            ("::", "::ffff:ffff"),
            ("64:ff9b:1::", "64:ff9b:1:ffff:ffff:ffff:ffff:ffff"),
            ("100::", "100::ffff:ffff:ffff:ffff"),
            ("2001::", "2001:0:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("2001:2::", "2001:2:0:ffff:ffff:ffff:ffff:ffff"),
            ("2001:db8::", "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("3fff::", "3fff:fff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("fc00::", "fdff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("fe80::", "febf:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("fec0::", "feff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
            ("ff00::", "ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff"),
        ] {
            assert!(!public(first), "{first}");
            assert!(!public(last), "{last}");
        }
        for outside in [
            "64:ff9b:2::",
            "100:0:0:1::",
            "2001:1::",
            "2001:2:1::",
            "2001:db7:ffff:ffff:ffff:ffff:ffff:ffff",
            "2001:db9::",
            "3ffe:ffff::",
            "3fff:1000::",
            "4000::",
            "fbff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "fe00::",
            "2606:4700:4700::1111",
            "2a00:1450:4001::1",
        ] {
            assert!(public(outside), "{outside}");
        }
    }

    #[test]
    fn ipv4_inside_ipv6_is_judged_as_ipv4() {
        for (mapped, nat64, six_to_four, ok) in [
            (
                "::ffff:127.0.0.1",
                "64:ff9b::127.0.0.1",
                "2002:7f00:1::",
                false,
            ),
            (
                "::ffff:10.1.2.3",
                "64:ff9b::10.1.2.3",
                "2002:a01:203::1",
                false,
            ),
            (
                "::ffff:169.254.169.254",
                "64:ff9b::169.254.169.254",
                "2002:a9fe:a9fe::",
                false,
            ),
            (
                "::ffff:100.64.0.1",
                "64:ff9b::100.64.0.1",
                "2002:6440:1::",
                false,
            ),
            ("::ffff:0.0.0.0", "64:ff9b::", "2002::", false),
            (
                "::ffff:8.8.8.8",
                "64:ff9b::8.8.8.8",
                "2002:808:808::1",
                true,
            ),
            (
                "::ffff:140.82.121.3",
                "64:ff9b::140.82.121.3",
                "2002:8c52:7903::",
                true,
            ),
        ] {
            for a in [mapped, nat64, six_to_four] {
                assert_eq!(public(a), ok, "{a}");
            }
        }
        // IPv4-compatible (deprecated) is refused whatever it carries.
        assert!(!public("::8.8.8.8"));
    }

    #[tokio::test]
    async fn a_mixed_answer_keeps_the_public_addresses_in_order() {
        let lookup = |_: &str| {
            Ok([
                "10.0.0.1",
                "140.82.121.3",
                "::1",
                "2606:4700::1",
                "127.0.0.1",
            ]
            .iter()
            .map(|a| a.parse().unwrap())
            .collect())
        };
        let r = PublicOnly::new(Arc::new(lookup));
        let kept = r.resolve_public("git.test").await.unwrap();
        assert_eq!(
            kept,
            [
                "140.82.121.3".parse::<IpAddr>().unwrap(),
                "2606:4700::1".parse().unwrap()
            ]
        );
    }

    #[tokio::test]
    async fn nothing_public_is_not_public() {
        let lookup = |_: &str| Ok(vec!["127.0.0.1".parse().unwrap(), "::1".parse().unwrap()]);
        let r = PublicOnly::new(Arc::new(lookup));
        match r.resolve_public("git.test").await {
            Err(ResolveError::NotPublic(np)) => assert_eq!(np.host, "git.test"),
            other => panic!("{other:?}"),
        }
        let empty = PublicOnly::new(Arc::new(|_: &str| Ok(vec![])));
        assert!(matches!(
            empty.resolve_public("git.test").await,
            Err(ResolveError::NotPublic(_))
        ));
    }

    #[tokio::test]
    async fn a_lookup_error_is_not_not_public() {
        let r = PublicOnly::new(Arc::new(|_: &str| {
            Err(io::Error::new(io::ErrorKind::NotFound, "no such host"))
        }));
        assert!(matches!(
            r.resolve_public("git.test").await,
            Err(ResolveError::Lookup(_))
        ));
    }
}
