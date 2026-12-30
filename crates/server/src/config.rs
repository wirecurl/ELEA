//! The server's configuration, read from `ELEA_*` environment variables and validated at start-up.

use std::fmt;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use jiff::civil::Time;
use url::Url;

use crate::auth::token::Token;
use crate::proxies::TrustedProxies;

const DEFAULT_ADDR: &str = "127.0.0.1:8470";
const DEFAULT_NIGHTLY_AT: Time = Time::constant(3, 0, 0, 0);
pub(crate) const DATABASE_FILE: &str = "elea.sqlite";
const SECRET_KEY_FILE: &str = "secret.key";
/// 50 GiB: more than any phone records in one video, and still a bound on a client that never stops sending.
const DEFAULT_MAX_UPLOAD_BYTES: u64 = 50 * 1024 * 1024 * 1024;

/// The validated configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// Where the server listens.
    pub addr: SocketAddr,
    /// Originals, the database and snapshots: everything a backup must contain.
    pub data_dir: PathBuf,
    /// Where the originals are instead, such as on a network share; the database stays in the data directory.
    pub originals_dir: Option<PathBuf>,
    /// Thumbnails, previews and transcodes, which can be deleted and rebuilt.
    pub derived_dir: PathBuf,
    /// The built web app, served for every path outside `/api` when set.
    pub web_dir: Option<PathBuf>,
    /// A folder users import photos from, which is only read.
    pub import_dir: Option<PathBuf>,
    /// The address users reach the server at, used for invitation links and the origin check.
    pub public_url: Option<PublicUrl>,
    /// The key that seals secrets in the database; `secret.key` in the data directory unless set.
    pub secret_key_file: PathBuf,
    /// The largest file an upload may carry.
    pub max_upload_bytes: u64,
    /// When the daily jobs run that have no time of their own, in the server's time zone.
    pub nightly_at: Time,
    /// The reverse proxies whose `X-Forwarded-For` names the client; none unless set.
    pub trusted_proxies: TrustedProxies,
    /// A mirror of the model files of smart search and text recognition, such as on the local network; without one they
    /// come from their publishers.
    pub models_url: Option<Url>,
}

impl Config {
    /// Reads the configuration from the process environment.
    pub fn from_env() -> Result<Self, Error> {
        Self::from_vars(|name| std::env::var_os(name).map(|value| value.into_string().map_err(|_| name)))
    }

    /// Reads the configuration through `var`, which yields a variable's value or the name of a variable that is not
    /// valid Unicode. Empty values count as unset.
    fn from_vars(var: impl Fn(&'static str) -> Option<Result<String, &'static str>>) -> Result<Self, Error> {
        let get = |name: &'static str| match var(name) {
            Some(Ok(value)) if value.is_empty() => Ok(None),
            Some(Ok(value)) => Ok(Some(value)),
            Some(Err(name)) => Err(Error::NotUnicode(name)),
            None => Ok(None),
        };
        let addr = get("ELEA_ADDR")?.unwrap_or_else(|| DEFAULT_ADDR.to_owned());
        let addr = addr.parse().map_err(|_| Error::Invalid { name: "ELEA_ADDR", reason: "not a host:port address" })?;
        let data_dir: PathBuf = get("ELEA_DATA_DIR")?.ok_or(Error::Missing("ELEA_DATA_DIR"))?.into();
        let originals_dir = get("ELEA_ORIGINALS_DIR")?.map(PathBuf::from);
        let derived_dir = get("ELEA_DERIVED_DIR")?.ok_or(Error::Missing("ELEA_DERIVED_DIR"))?.into();
        let web_dir = get("ELEA_WEB_DIR")?.map(PathBuf::from);
        let import_dir = get("ELEA_IMPORT_DIR")?.map(PathBuf::from);
        let public_url = get("ELEA_PUBLIC_URL")?
            .map(|url| PublicUrl::parse(&url).map_err(|reason| Error::Invalid { name: "ELEA_PUBLIC_URL", reason }))
            .transpose()?;
        let secret_key_file =
            get("ELEA_SECRET_KEY_FILE")?.map_or_else(|| data_dir.join(SECRET_KEY_FILE), PathBuf::from);
        let max_upload_bytes = match get("ELEA_MAX_UPLOAD_BYTES")? {
            Some(value) => value
                .parse()
                .ok()
                .filter(|&bytes| bytes > 0)
                .ok_or(Error::Invalid { name: "ELEA_MAX_UPLOAD_BYTES", reason: "is not a positive number of bytes" })?,
            None => DEFAULT_MAX_UPLOAD_BYTES,
        };
        let nightly_at = get("ELEA_NIGHTLY_AT")?
            .map(|at| parse_time(&at).ok_or(Error::Invalid { name: "ELEA_NIGHTLY_AT", reason: "is not a time HH:MM" }))
            .transpose()?
            .unwrap_or(DEFAULT_NIGHTLY_AT);
        let trusted_proxies = get("ELEA_TRUSTED_PROXIES")?
            .map(|list| {
                TrustedProxies::parse(&list).map_err(|entry| Error::InvalidEntry {
                    name: "ELEA_TRUSTED_PROXIES",
                    entry,
                    reason: "is not an IP address or a network such as 10.0.0.0/8",
                })
            })
            .transpose()?
            .unwrap_or_default();
        let models_url = get("ELEA_MODELS_URL")?.as_deref().map(models_url).transpose()?;
        Ok(Self {
            addr,
            data_dir,
            originals_dir,
            derived_dir,
            web_dir,
            import_dir,
            public_url,
            secret_key_file,
            max_upload_bytes,
            nightly_at,
            trusted_proxies,
            models_url,
        })
    }

    /// Creates the data directories if they are missing and checks the directories against each other.
    pub fn prepare(&self) -> Result<(), Error> {
        let data = create(&self.data_dir, "ELEA_DATA_DIR")?;
        let derived = create(&self.derived_dir, "ELEA_DERIVED_DIR")?;
        // Derived files may be deleted at any time, so their directory must never contain originals.
        if data.starts_with(&derived) || derived.starts_with(&data) {
            return Err(Error::Invalid {
                name: "ELEA_DERIVED_DIR",
                reason: "must be outside ELEA_DATA_DIR and must not contain it",
            });
        }
        if let Some(web_dir) = &self.web_dir
            && !web_dir.join("index.html").is_file()
        {
            return Err(Error::Invalid { name: "ELEA_WEB_DIR", reason: "has no index.html" });
        }
        // A disk that is not connected keeps nobody from their photos: imports from it fail until it is.
        if let Some(import) = self.import_dir.as_deref().and_then(|dir| dir.canonicalize().ok())
            && [&data, &derived].into_iter().any(|own| own.starts_with(&import) || import.starts_with(own))
        {
            return Err(Error::Invalid {
                name: "ELEA_IMPORT_DIR",
                reason: "must be outside ELEA_DATA_DIR and ELEA_DERIVED_DIR and must not contain them",
            });
        }
        Ok(())
    }

    /// The directory of the originals, when they have one of their own, checked against the others. It is not created: one
    /// that is missing is a share that is not mounted. Blocks.
    pub fn own_originals(&self) -> Result<Option<PathBuf>, Error> {
        let Some(dir) = &self.originals_dir else { return Ok(None) };
        let originals = dir.canonicalize().map_err(|error| Error::Originals { path: dir.clone(), error })?;
        let others = [Some(&self.data_dir), Some(&self.derived_dir), self.import_dir.as_ref()];
        for other in others.into_iter().flatten().filter_map(|other| other.canonicalize().ok()) {
            if other.starts_with(&originals) || originals.starts_with(&other) {
                return Err(Error::Invalid {
                    name: "ELEA_ORIGINALS_DIR",
                    reason: "must be outside ELEA_DATA_DIR, ELEA_DERIVED_DIR and ELEA_IMPORT_DIR and must not contain \
                             them",
                });
            }
        }
        Ok(Some(originals))
    }

    /// The path of the database file.
    #[must_use]
    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join(DATABASE_FILE)
    }
}

/// The names of the model files are joined to it, so it must name a directory.
fn models_url(text: &str) -> Result<Url, Error> {
    let invalid = || Error::Invalid {
        name: "ELEA_MODELS_URL",
        reason: "is not an http or https address of a directory, ending in /",
    };
    let url = Url::parse(text).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || !url.path().ends_with('/') || url.query().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

/// A 24-hour time written `HH:MM`.
/// A time as `HH:MM`.
pub fn parse_time(text: &str) -> Option<Time> {
    let (hour, minute) = text.split_once(':')?;
    let digits = |part: &str| part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
    if !digits(hour) || !digits(minute) {
        return None;
    }
    Time::new(hour.parse().ok()?, minute.parse().ok()?, 0, 0).ok()
}

fn create(dir: &Path, name: &'static str) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(dir).and_then(|()| dir.canonicalize()).map_err(|error| Error::Directory {
        name,
        path: dir.to_owned(),
        error,
    })
}

/// The base URL users reach the server at: `http` or `https`, a host and an optional port, nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicUrl {
    /// The normalised origin: lowercase, without a default port and without a trailing slash.
    origin: String,
    secure: bool,
}

impl PublicUrl {
    pub(crate) fn parse(url: &str) -> Result<Self, &'static str> {
        let url = url.strip_suffix('/').unwrap_or(url).to_ascii_lowercase();
        let (scheme, authority) = url.split_once("://").ok_or("must start with http:// or https://")?;
        let (secure, default_port) = match scheme {
            "http" => (false, "80"),
            "https" => (true, "443"),
            _ => return Err("must start with http:// or https://"),
        };
        let (host, port) = split_authority(authority)?;
        let origin = match port {
            Some(port) if port != default_port => format!("{scheme}://{host}:{port}"),
            _ => format!("{scheme}://{host}"),
        };
        Ok(Self { origin, secure })
    }

    /// The origin as browsers send it in the `Origin` header.
    #[must_use]
    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The link that opens an invitation in the web app.
    #[must_use]
    pub fn invitation_url(&self, token: &Token) -> String {
        format!("{}/invite/{}", self.origin, token.as_str())
    }

    /// The link that shows an album to people without an account.
    #[must_use]
    pub fn album_link_url(&self, token: &Token) -> String {
        format!("{}/s/{}", self.origin, token.as_str())
    }

    /// The page that signs an app in after its sign-in through the browser started.
    #[must_use]
    pub fn app_sign_in_url(&self, request: &Token) -> String {
        format!("{}/app-sign-in?request={}", self.origin, request.as_str())
    }

    /// Whether the server is reached through TLS, so cookies must be `Secure`.
    #[must_use]
    pub fn is_secure(&self) -> bool {
        self.secure
    }
}

impl fmt::Display for PublicUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.origin)
    }
}

/// Splits `host[:port]` or `[ipv6][:port]` and checks both parts.
fn split_authority(authority: &str) -> Result<(&str, Option<&str>), &'static str> {
    const NO_PATH: &str = "must be only a scheme, a host and an optional port";
    let host_end = if let Some(rest) = authority.strip_prefix('[') {
        let address = rest.split(']').next().filter(|_| rest.contains(']')).ok_or(NO_PATH)?;
        if address.is_empty() || !address.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '.') {
            return Err(NO_PATH);
        }
        address.len() + 2
    } else {
        let end = authority.find(':').unwrap_or(authority.len());
        if end == 0 || !authority[..end].chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
            return Err(NO_PATH);
        }
        end
    };
    let (host, rest) = authority.split_at(host_end);
    let port = match rest {
        "" => None,
        rest => Some(rest.strip_prefix(':').ok_or(NO_PATH)?),
    };
    if let Some(port) = port
        && !(port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|port| port > 0))
    {
        return Err("has an invalid port");
    }
    Ok((host, port))
}

/// A configuration problem, reported at start-up.
#[derive(Debug)]
pub enum Error {
    Missing(&'static str),
    NotUnicode(&'static str),
    Invalid {
        name: &'static str,
        reason: &'static str,
    },
    /// One entry of a list is invalid.
    InvalidEntry {
        name: &'static str,
        entry: String,
        reason: &'static str,
    },
    Directory {
        name: &'static str,
        path: PathBuf,
        error: std::io::Error,
    },
    /// The directory of the originals cannot be opened.
    Originals {
        path: PathBuf,
        error: std::io::Error,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(f, "{name} is not set"),
            Self::NotUnicode(name) => write!(f, "{name} is not valid Unicode"),
            Self::Invalid { name, reason } => write!(f, "{name} {reason}"),
            Self::InvalidEntry { name, entry, reason } => write!(f, "{name}: `{entry}` {reason}"),
            Self::Directory { name, path, error } => {
                write!(f, "{name}: cannot create or open {}: {error}", path.display())
            }
            Self::Originals { path, error } => write!(
                f,
                "ELEA_ORIGINALS_DIR: cannot open {}: {error}. It must be there already, as one that is missing may be a \
                 network share that is not mounted",
                path.display()
            ),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use jiff::civil::Time;

    use super::{Config, Error, PublicUrl};
    use crate::proxies::TrustedProxies;

    fn config(vars: &[(&'static str, &str)]) -> Result<Config, Error> {
        let vars: HashMap<_, _> = vars.iter().map(|&(name, value)| (name, value.to_owned())).collect();
        Config::from_vars(|name| vars.get(name).cloned().map(Ok))
    }

    const DIRS: [(&str, &str); 2] = [("ELEA_DATA_DIR", "/srv/data"), ("ELEA_DERIVED_DIR", "/srv/derived")];

    #[test]
    fn reads_the_minimal_configuration_with_defaults() {
        let config = config(&DIRS).expect("valid");

        assert_eq!(config.addr.to_string(), "127.0.0.1:8470");
        assert_eq!(config.data_dir, PathBuf::from("/srv/data"));
        assert_eq!(config.derived_dir, PathBuf::from("/srv/derived"));
        assert_eq!(config.database_path(), PathBuf::from("/srv/data/elea.sqlite"));
        assert_eq!(config.originals_dir, None);
        assert_eq!(config.web_dir, None);
        assert_eq!(config.import_dir, None);
        assert_eq!(config.public_url, None);
        assert_eq!(config.secret_key_file, PathBuf::from("/srv/data/secret.key"));
        assert_eq!(config.max_upload_bytes, 50 * 1024 * 1024 * 1024);
        assert_eq!(config.nightly_at, Time::constant(3, 0, 0, 0));
        assert_eq!(config.trusted_proxies, TrustedProxies::default());
        assert_eq!(config.models_url, None);
    }

    #[test]
    fn reads_every_variable() {
        let config = config(&[
            DIRS[0],
            DIRS[1],
            ("ELEA_ORIGINALS_DIR", "/mnt/nas/elea"),
            ("ELEA_ADDR", "0.0.0.0:9000"),
            ("ELEA_WEB_DIR", "/app/web"),
            ("ELEA_IMPORT_DIR", "/import"),
            ("ELEA_PUBLIC_URL", "https://photos.example.org/"),
            ("ELEA_SECRET_KEY_FILE", "/run/secrets/elea.key"),
            ("ELEA_MAX_UPLOAD_BYTES", "1048576"),
            ("ELEA_NIGHTLY_AT", "23:45"),
            ("ELEA_TRUSTED_PROXIES", "127.0.0.1, fd7a:115c:a1e0::/48"),
            ("ELEA_MODELS_URL", "http://mirror.lan/elea/models/"),
        ])
        .expect("valid");
        assert_eq!(config.max_upload_bytes, 1_048_576);

        assert_eq!(config.addr.to_string(), "0.0.0.0:9000");
        assert_eq!(config.originals_dir, Some(PathBuf::from("/mnt/nas/elea")));
        assert_eq!(config.web_dir, Some(PathBuf::from("/app/web")));
        assert_eq!(config.import_dir, Some(PathBuf::from("/import")));
        assert_eq!(config.public_url.as_ref().map(PublicUrl::origin), Some("https://photos.example.org"));
        assert_eq!(config.secret_key_file, PathBuf::from("/run/secrets/elea.key"));
        assert_eq!(config.nightly_at, Time::constant(23, 45, 0, 0));
        assert_eq!(config.trusted_proxies, TrustedProxies::parse("127.0.0.1,fd7a:115c:a1e0::/48").expect("valid"));
        assert_eq!(config.models_url.as_ref().map(url::Url::as_str), Some("http://mirror.lan/elea/models/"));
    }

    #[test]
    fn the_models_url_names_a_web_directory() {
        for text in
            ["mirror.lan/models/", "ftp://mirror.lan/models/", "https://mirror.lan/models", "https://mirror.lan/m/?a=1"]
        {
            assert!(
                matches!(
                    config_error(&[DIRS[0], DIRS[1], ("ELEA_MODELS_URL", text)]),
                    Error::Invalid { name: "ELEA_MODELS_URL", .. }
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn names_the_trusted_proxy_that_is_invalid() {
        let error = config_error(&[DIRS[0], DIRS[1], ("ELEA_TRUSTED_PROXIES", "10.0.0.0/8, proxy.lan")]);

        assert_eq!(
            error.to_string(),
            "ELEA_TRUSTED_PROXIES: `proxy.lan` is not an IP address or a network such as 10.0.0.0/8"
        );
    }

    #[test]
    fn the_nightly_time_is_hours_and_minutes() {
        for (text, expected) in [("00:00", Time::constant(0, 0, 0, 0)), ("03:00", Time::constant(3, 0, 0, 0))] {
            let config = config(&[DIRS[0], DIRS[1], ("ELEA_NIGHTLY_AT", text)]).expect("valid");
            assert_eq!(config.nightly_at, expected, "{text}");
        }
        for text in ["24:00", "3:00", "03:60", "03:00:00", "0300", "03-00", " 03:00", "+3:00", "ab:cd"] {
            assert!(
                matches!(
                    config_error(&[DIRS[0], DIRS[1], ("ELEA_NIGHTLY_AT", text)]),
                    Error::Invalid { name: "ELEA_NIGHTLY_AT", .. }
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn empty_values_count_as_unset() {
        let config = config(&[DIRS[0], DIRS[1], ("ELEA_ADDR", ""), ("ELEA_WEB_DIR", ""), ("ELEA_PUBLIC_URL", "")])
            .expect("valid");
        assert_eq!(config.addr.to_string(), "127.0.0.1:8470");
        assert_eq!(config.web_dir, None);

        assert!(matches!(config_error(&[("ELEA_DATA_DIR", ""), DIRS[1]]), Error::Missing("ELEA_DATA_DIR")));
    }

    fn config_error(vars: &[(&'static str, &str)]) -> Error {
        config(vars).expect_err("invalid")
    }

    #[test]
    fn rejects_missing_and_invalid_values() {
        assert!(matches!(config_error(&[DIRS[1]]), Error::Missing("ELEA_DATA_DIR")));
        assert!(matches!(config_error(&[DIRS[0]]), Error::Missing("ELEA_DERIVED_DIR")));
        assert!(matches!(
            config_error(&[DIRS[0], DIRS[1], ("ELEA_ADDR", "localhost")]),
            Error::Invalid { name: "ELEA_ADDR", .. }
        ));
        assert!(matches!(
            config_error(&[DIRS[0], DIRS[1], ("ELEA_PUBLIC_URL", "photos.example.org")]),
            Error::Invalid { name: "ELEA_PUBLIC_URL", .. }
        ));
        for bytes in ["0", "-1", "1 GiB", "1.5", "18446744073709551616"] {
            assert!(matches!(
                config_error(&[DIRS[0], DIRS[1], ("ELEA_MAX_UPLOAD_BYTES", bytes)]),
                Error::Invalid { name: "ELEA_MAX_UPLOAD_BYTES", .. }
            ));
        }
    }

    #[test]
    fn reports_a_variable_that_is_not_unicode() {
        let result = Config::from_vars(|name| (name == "ELEA_DATA_DIR").then_some(Err(name)));

        assert!(matches!(result, Err(Error::NotUnicode("ELEA_DATA_DIR"))));
    }

    #[test]
    fn normalises_the_public_url() {
        let parse = |url| PublicUrl::parse(url).map(|url| (url.origin().to_owned(), url.is_secure()));

        assert_eq!(parse("https://Photos.Example.org"), Ok(("https://photos.example.org".to_owned(), true)));
        assert_eq!(parse("https://photos.example.org:443/"), Ok(("https://photos.example.org".to_owned(), true)));
        assert_eq!(parse("http://localhost:80"), Ok(("http://localhost".to_owned(), false)));
        assert_eq!(parse("http://localhost:5470"), Ok(("http://localhost:5470".to_owned(), false)));
        assert_eq!(parse("https://localhost:80"), Ok(("https://localhost:80".to_owned(), true)));
        assert_eq!(parse("http://192.168.1.2:8470"), Ok(("http://192.168.1.2:8470".to_owned(), false)));
        assert_eq!(parse("http://[::1]:8470"), Ok(("http://[::1]:8470".to_owned(), false)));
        assert_eq!(parse("http://[fd00::1]"), Ok(("http://[fd00::1]".to_owned(), false)));
    }

    #[test]
    fn rejects_public_urls_with_anything_but_scheme_host_and_port() {
        for url in [
            "",
            "photos.example.org",
            "ftp://photos.example.org",
            "https://",
            "https://photos.example.org/elea",
            "https://photos.example.org?x=1",
            "https://photos.example.org#top",
            "https://user@photos.example.org",
            "https://photos example.org",
            "https://photos.example.org:",
            "https://photos.example.org:0",
            "https://photos.example.org:65536",
            "https://photos.example.org:+80",
            "https://photos.example.org:80:80",
            "http://[::1",
            "http://[]:80",
            "http://[::1]x",
            "http://[::1]:x",
        ] {
            assert!(PublicUrl::parse(url).is_err(), "{url:?} should be rejected");
        }
    }

    #[test]
    fn prepare_creates_the_directories() {
        let root = tempfile::tempdir().expect("temporary directory");
        let data = root.path().join("a/data");
        let derived = root.path().join("b/derived");
        let config = config(&[
            ("ELEA_DATA_DIR", data.to_str().expect("UTF-8 path")),
            ("ELEA_DERIVED_DIR", derived.to_str().expect("UTF-8 path")),
        ])
        .expect("valid");

        config.prepare().expect("prepare");

        assert!(data.is_dir());
        assert!(derived.is_dir());
    }

    #[test]
    fn prepare_rejects_nested_or_equal_directories() {
        let root = tempfile::tempdir().expect("temporary directory");
        let path = |sub: &str| root.path().join(sub).to_str().expect("UTF-8 path").to_owned();
        for (data, derived) in [("data", "data"), ("data", "data/derived"), ("derived/data", "derived")] {
            let config =
                config(&[("ELEA_DATA_DIR", &path(data)), ("ELEA_DERIVED_DIR", &path(derived))]).expect("valid");

            let result = config.prepare();

            assert!(matches!(result, Err(Error::Invalid { name: "ELEA_DERIVED_DIR", .. })), "{data} and {derived}");
        }
    }

    #[test]
    fn prepare_requires_an_index_in_the_web_directory() {
        let root = tempfile::tempdir().expect("temporary directory");
        let path = |sub: &str| root.path().join(sub).to_str().expect("UTF-8 path").to_owned();
        std::fs::create_dir(root.path().join("web")).expect("web directory");
        let config = config(&[
            ("ELEA_DATA_DIR", &path("data")),
            ("ELEA_DERIVED_DIR", &path("derived")),
            ("ELEA_WEB_DIR", &path("web")),
        ])
        .expect("valid");

        assert!(matches!(config.prepare(), Err(Error::Invalid { name: "ELEA_WEB_DIR", .. })));
        std::fs::write(root.path().join("web/index.html"), "<!doctype html>").expect("index");
        assert!(config.prepare().is_ok());
    }

    #[test]
    fn prepare_reports_a_directory_it_cannot_create() {
        let root = tempfile::tempdir().expect("temporary directory");
        let file = root.path().join("file");
        std::fs::write(&file, "").expect("file");
        let config = config(&[
            ("ELEA_DATA_DIR", file.join("data").to_str().expect("UTF-8 path")),
            ("ELEA_DERIVED_DIR", root.path().join("derived").to_str().expect("UTF-8 path")),
        ])
        .expect("valid");

        assert!(matches!(config.prepare(), Err(Error::Directory { name: "ELEA_DATA_DIR", .. })));
    }
    #[test]
    fn the_import_folder_is_none_of_the_servers_own() {
        let dir = tempfile::tempdir().expect("a directory");
        let at = |name: &str| dir.path().join(name).to_str().expect("a path").to_owned();
        let (data, derived) = (at("data"), at("derived"));
        let config_with = |import: &str| {
            config(&[("ELEA_DATA_DIR", &data), ("ELEA_DERIVED_DIR", &derived), ("ELEA_IMPORT_DIR", import)])
                .expect("valid")
        };
        std::fs::create_dir(at("photos")).expect("a folder");
        assert!(config_with(&at("photos")).prepare().is_ok());
        assert!(config_with(&at("unplugged")).prepare().is_ok(), "a disk may come later");
        std::os::unix::fs::symlink(&data, at("link")).expect("a link");
        std::fs::create_dir(at("data/below")).expect("a folder");
        for own in ["", "data", "data/below", "derived", "link"] {
            assert!(
                matches!(config_with(&at(own)).prepare(), Err(Error::Invalid { name: "ELEA_IMPORT_DIR", .. })),
                "{own}"
            );
        }
    }
}
