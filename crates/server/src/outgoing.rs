//! The addresses the server connects to for services an admin configured, such as an Immich or an OIDC provider.
//!
//! They usually run on the local network, so private and loopback addresses are allowed. Refused are addresses
//! that are not one host (unspecified, broadcast, multicast, reserved), link-local ones, where cloud metadata services
//! answer, and the metadata services on other addresses. A host name is resolved once, every address it resolves to
//! must pass, and the client connects only to those, so a second DNS answer cannot point it elsewhere.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use url::{Host, Url};

const RESOLVE_TIMEOUT: Duration = Duration::from_secs(10);
/// Cloud metadata services outside the link-local ranges: Alibaba Cloud and AWS over IPv6.
const METADATA_V4: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);
const METADATA_V6: Ipv6Addr = Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254);
/// IPv4 addresses translated into IPv6 by NAT64 (RFC 6052).
const NAT64_PREFIX: [u16; 6] = [0x64, 0xff9b, 0, 0, 0, 0];

/// Why the server does not connect to an address.
#[derive(Debug)]
pub enum Refused {
    /// The host is or resolves to an address the server never connects to.
    Blocked(IpAddr),
    /// The host name did not resolve, or not in time.
    Unresolved(io::Error),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Blocked(ip) => write!(f, "the server does not connect to {ip}"),
            Self::Unresolved(error) => write!(f, "the host name does not resolve: {error}"),
        }
    }
}

impl std::error::Error for Refused {}

/// The addresses to connect to for `base`, each with its port, when all of them are allowed.
pub async fn resolve(base: &Url) -> Result<Vec<SocketAddr>, Refused> {
    let port = base.port_or_known_default().ok_or_else(|| unresolved("the address has no port"))?;
    let addresses: Vec<SocketAddr> = match base.host() {
        Some(Host::Ipv4(ip)) => vec![SocketAddr::new(ip.into(), port)],
        Some(Host::Ipv6(ip)) => vec![SocketAddr::new(ip.into(), port)],
        Some(Host::Domain(domain)) => {
            let lookup = tokio::net::lookup_host((domain, port));
            tokio::time::timeout(RESOLVE_TIMEOUT, lookup)
                .await
                .map_err(|_| unresolved("no answer in time"))?
                .map_err(Refused::Unresolved)?
                .collect()
        }
        None => return Err(unresolved("the address has no host")),
    };
    if addresses.is_empty() {
        return Err(unresolved("no addresses"));
    }
    if let Some(blocked) = addresses.iter().map(SocketAddr::ip).find(|ip| !allowed(*ip)) {
        return Err(Refused::Blocked(blocked));
    }
    Ok(addresses)
}

fn unresolved(message: &'static str) -> Refused {
    Refused::Unresolved(io::Error::new(io::ErrorKind::NotFound, message))
}

/// Whether the server may connect to `ip`.
pub fn allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => allowed_v4(ip),
        IpAddr::V6(ip) => {
            if let Some(v4) = ip.to_ipv4_mapped().or_else(|| nat64(ip)) {
                return allowed_v4(v4);
            }
            !(ip.is_unspecified() || ip.is_multicast() || ip.is_unicast_link_local() || ip == METADATA_V6)
        }
    }
}

fn allowed_v4(ip: Ipv4Addr) -> bool {
    let [first, ..] = ip.octets();
    // 0.0.0.0/8 reaches the host itself on Linux; 240.0.0.0/4, the broadcast address among them, is reserved.
    !(first == 0 || first >= 240 || ip.is_multicast() || ip.is_link_local() || ip == METADATA_V4)
}

fn nat64(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let segments = ip.segments();
    (segments[..6] == NAT64_PREFIX).then(|| {
        let [.., high, low] = segments;
        Ipv4Addr::from((u32::from(high) << 16) | u32::from(low))
    })
}

#[cfg(test)]
mod tests {
    use std::net::IpAddr;

    use url::Url;

    use super::{Refused, allowed, resolve};

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an IP address")
    }

    #[test]
    fn allows_hosts_on_the_local_network_and_beyond() {
        for text in [
            "192.168.1.5",
            "10.0.0.2",
            "172.16.0.1",
            "127.0.0.1",
            "100.64.1.2",
            "8.8.8.8",
            "::1",
            "fd12:3456::1",
            "2001:db8::1",
            "::ffff:192.168.1.5",
            "64:ff9b::808:808",
        ] {
            assert!(allowed(ip(text)), "{text}");
        }
    }

    #[test]
    fn refuses_link_local_metadata_and_what_is_not_one_host() {
        for text in [
            "169.254.169.254",
            "169.254.0.1",
            "100.100.100.200",
            "0.0.0.0",
            "0.1.2.3",
            "255.255.255.255",
            "240.0.0.1",
            "224.0.0.1",
            "239.255.255.250",
            "::",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "fd00:ec2::254",
            "::ffff:169.254.169.254",
            "::ffff:0.0.0.0",
            "64:ff9b::a9fe:a9fe",
        ] {
            assert!(!allowed(ip(text)), "{text}");
        }
    }

    #[tokio::test]
    async fn resolves_a_name_to_its_addresses_with_the_port() {
        let addresses = resolve(&Url::parse("http://localhost:2283/").expect("URL")).await.expect("resolved");

        assert_ne!(addresses.len(), 0);
        assert!(addresses.iter().all(|address| address.ip().is_loopback() && address.port() == 2283));
        let https = resolve(&Url::parse("https://127.0.0.1/").expect("URL")).await.expect("resolved");
        assert_eq!(https, vec!["127.0.0.1:443".parse().expect("address")]);
    }

    #[tokio::test]
    async fn refuses_blocked_literals_and_names_that_do_not_resolve() {
        for url in ["http://169.254.169.254/", "http://[fe80::1]:2283/", "http://[::ffff:a9fe:a9fe]/"] {
            let result = resolve(&Url::parse(url).expect("URL")).await;
            assert!(matches!(result, Err(Refused::Blocked(_))), "{url}");
        }
        let result = resolve(&Url::parse("http://immich.invalid/").expect("URL")).await;
        assert!(matches!(result, Err(Refused::Unresolved(_))));
    }
}
