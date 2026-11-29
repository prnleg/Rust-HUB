//! Outbound-fetch guard. hub-server fetches URLs that come from clients and add-ons (images, the
//! transcoder's source): those must point to the public internet, never to the home network or
//! the server itself (no SSRF into admin panels, databases, the router, ...). The only private target
//! allowed is stremio-server, for the transcoder.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};

fn private_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && (64..128).contains(&o[1])) // carrier-grade NAT
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19)) // benchmarking
        || o[0] >= 240
}

fn private_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return private_v4(v4);
    }
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // unique local
        || (s[0] & 0xffc0) == 0xfe80 // link local
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x0064 && s[1] == 0xff9b) // NAT64 (could reach private v4)
}

pub fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => private_v4(v),
        IpAddr::V6(v) => private_v6(v),
    }
}

/// An allowed client range: an IP or CIDR ("192.168.1.0/24", "192.168.1.20", "fd00::/8").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    net: IpAddr,
    bits: u8,
}

impl Range {
    pub fn parse(s: &str) -> Option<Range> {
        let (ip, bits) = match s.trim().split_once('/') {
            Some((ip, b)) => (ip.parse::<IpAddr>().ok()?, Some(b.parse::<u8>().ok()?)),
            None => (s.trim().parse::<IpAddr>().ok()?, None),
        };
        let max = if ip.is_ipv4() { 32 } else { 128 };
        let bits = bits.unwrap_or(max);
        (bits <= max).then_some(Range { net: ip, bits })
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v) => v.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v => v,
        };
        let (a, b, max) = match (self.net, ip) {
            (IpAddr::V4(n), IpAddr::V4(i)) => (u32::from(n) as u128, u32::from(i) as u128, 32),
            (IpAddr::V6(n), IpAddr::V6(i)) => (u128::from(n), u128::from(i), 128),
            _ => return false,
        };
        if self.bits == 0 {
            return true;
        }
        let shift = max - self.bits as u32;
        (a >> shift) == (b >> shift)
    }
}

/// May this client connect? Loopback always; otherwise any range in `allow` (empty = anyone).
pub fn client_allowed(ip: IpAddr, allow: &[Range]) -> bool {
    let ip4 = match ip {
        IpAddr::V6(v) => v.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v => v,
    };
    allow.is_empty() || ip4.is_loopback() || allow.iter().any(|r| r.contains(ip4))
}

/// host:port of an http(s) URL.
fn host_port(url: &reqwest::Url) -> Option<(String, u16)> {
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    Some((
        url.host_str()?.trim_matches(['[', ']']).to_string(),
        url.port_or_known_default()?,
    ))
}

/// Ok when every address the URL's host resolves to is public (blocking DNS: call from
/// `spawn_blocking` or a redirect policy).
pub fn check_public_blocking(url: &reqwest::Url) -> Result<(), String> {
    let (host, port) = host_port(url).ok_or("only http(s) links")?;
    let addrs: Vec<_> = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| format!("{host}: {e}"))?
        .collect();
    if addrs.is_empty() {
        return Err(format!("{host}: no address"));
    }
    if let Some(a) = addrs.iter().find(|a| private_ip(a.ip())) {
        return Err(format!("{host} -> {} is not a public address", a.ip()));
    }
    Ok(())
}

/// Async version for handlers. `allow` = "host:port" entries that may be private (stremio-server).
pub async fn check_url(url: &str, allow: &[String]) -> Result<(), String> {
    let u = reqwest::Url::parse(url).map_err(|e| e.to_string())?;
    let (host, port) = host_port(&u).ok_or("only http(s) links")?;
    if allow.iter().any(|a| *a == format!("{host}:{port}")) {
        return Ok(());
    }
    tokio::task::spawn_blocking(move || check_public_blocking(&u))
        .await
        .map_err(|e| e.to_string())?
}

/// HTTP client for untrusted URLs: every redirect must also go to a public address.
pub fn untrusted_client() -> reqwest::Client {
    let policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("too many redirects");
        }
        match check_public_blocking(attempt.url()) {
            Ok(()) => attempt.follow(),
            Err(e) => attempt.error(e),
        }
    });
    reqwest::Client::builder()
        .user_agent("rust-hub/0.1")
        .timeout(std::time::Duration::from_secs(15))
        .redirect(policy)
        .build()
        .expect("untrusted http client")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list() {
        let allow: Vec<Range> = ["192.168.1.0/24", "10.0.0.7", "fd00::/8"]
            .iter()
            .filter_map(|r| Range::parse(r))
            .collect();
        assert_eq!(allow.len(), 3);
        let ok = |s: &str| client_allowed(s.parse().unwrap(), &allow);
        assert!(ok("192.168.1.42"));
        assert!(ok("10.0.0.7"));
        assert!(!ok("10.0.0.8"));
        assert!(!ok("192.168.2.1"));
        assert!(!ok("8.8.8.8"));
        assert!(ok("127.0.0.1"));
        assert!(ok("::ffff:192.168.1.9"));
        assert!(ok("fd12::1"));
        assert!(client_allowed("8.8.8.8".parse().unwrap(), &[]));
        assert!(Range::parse("192.168.1.0/33").is_none());
        assert!(Range::parse("nope").is_none());
    }

    #[test]
    fn private_ranges() {
        for s in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.10",
            "169.254.1.1",
            "0.0.0.0",
            "100.64.0.1",
            "255.255.255.255",
            "::1",
            "fd00::1",
            "fe80::1",
            "::ffff:192.168.0.1",
            "64:ff9b::c0a8:0001",
        ] {
            assert!(private_ip(s.parse().unwrap()), "{s} should be private");
        }
        for s in ["8.8.8.8", "151.101.1.1", "2606:4700::1111"] {
            assert!(!private_ip(s.parse().unwrap()), "{s} should be public");
        }
    }

    #[test]
    fn urls() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let allow = vec!["10.0.0.2:11470".to_string()];
        assert!(
            rt.block_on(check_url("http://10.0.0.2:11470/abc/0", &allow))
                .is_ok()
        );
        assert!(
            rt.block_on(check_url("http://10.0.0.2:9443/", &allow))
                .is_err()
        );
        assert!(
            rt.block_on(check_url("http://localhost:7070/", &allow))
                .is_err()
        );
        assert!(rt.block_on(check_url("http://[::1]/", &allow)).is_err());
        assert!(
            rt.block_on(check_url("file:///etc/passwd", &allow))
                .is_err()
        );
        assert!(
            rt.block_on(check_url("http://0x7f000001/", &allow))
                .is_err()
        );
    }
}
