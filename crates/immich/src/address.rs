use std::net::IpAddr;

use url::{Host, Url};

use crate::Error;

/// Parses the server address a user typed, such as `photos.example.com`,
/// `https://photos.example.com/api/` or `http://192.168.1.5:2283`, into the base URL that API
/// paths are appended to.
///
/// Plain HTTP is accepted only for hosts on the local network, because the API key travels with
/// every request.
pub fn parse_server_address(input: &str) -> Result<Url, Error> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(Error::InvalidAddress("the address is empty".into()));
    }
    let with_scheme = if trimmed.contains("://") { trimmed.to_owned() } else { format!("https://{trimmed}") };
    let mut url = Url::parse(&with_scheme).map_err(|error| Error::InvalidAddress(error.to_string()))?;
    match url.scheme() {
        "https" => {}
        "http" if is_local(&url) => {}
        "http" => {
            return Err(Error::InvalidAddress("plain HTTP is only allowed for servers on the local network".into()));
        }
        scheme => return Err(Error::InvalidAddress(format!("unsupported scheme {scheme}"))),
    }
    if url.host().is_none() {
        return Err(Error::InvalidAddress("the address has no host".into()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(Error::InvalidAddress("the address must not contain credentials".into()));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(Error::InvalidAddress("the address must not contain a query or fragment".into()));
    }

    let path = url.path().trim_end_matches('/');
    let path = path.strip_suffix("/api").unwrap_or(path).to_owned();
    url.set_path(&format!("{path}/"));
    Ok(url)
}

const LOCAL_SUFFIXES: [&str; 4] = [".localhost", ".local", ".lan", ".home.arpa"];

/// Whether the host of `url` is on the local network, where plain HTTP is allowed: a private, loopback or link-local
/// address, a name without dots or one under a local suffix such as `.lan`.
#[must_use]
pub fn is_local(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => is_local_ip(IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => is_local_ip(IpAddr::V6(ip)),
        // `Url` lower-cases domains, so the suffixes compare as they are.
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.');
            !domain.contains('.') || LOCAL_SUFFIXES.iter().any(|suffix| domain.ends_with(suffix))
        }
        None => false,
    }
}

fn is_local_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(input: &str) -> String {
        parse_server_address(input).expect("valid address").to_string()
    }

    #[test]
    fn adds_https_and_normalises_the_api_suffix() {
        assert_eq!(parsed("photos.example.com"), "https://photos.example.com/");
        assert_eq!(parsed("https://photos.example.com/api"), "https://photos.example.com/");
        assert_eq!(parsed("https://photos.example.com/api/"), "https://photos.example.com/");
        assert_eq!(parsed(" https://example.com/immich/api/ "), "https://example.com/immich/");
    }

    #[test]
    fn allows_plain_http_only_on_the_local_network() {
        assert_eq!(parsed("http://192.168.1.5:2283"), "http://192.168.1.5:2283/");
        assert_eq!(parsed("http://localhost:2283/api"), "http://localhost:2283/");
        assert_eq!(parsed("http://nas.local"), "http://nas.local/");
        assert_eq!(parsed("http://nas:2283"), "http://nas:2283/");
        assert_eq!(parsed("http://[fd00::1]"), "http://[fd00::1]/");
        assert!(parse_server_address("http://photos.example.com").is_err());
        assert!(parse_server_address("http://8.8.8.8").is_err());
    }

    #[test]
    fn rejects_what_cannot_be_a_server_address() {
        for input in [
            "",
            "   ",
            "ftp://example.com",
            "https://user:secret@example.com",
            "https://example.com/?a=b",
            "https://example.com/#top",
            "https://",
        ] {
            assert!(parse_server_address(input).is_err(), "{input:?} should be rejected");
        }
    }
}
