//! Validation of account fields at the API boundary.

use elea_protocol::MAX_VERSION_NAME;

use crate::error::Error;

/// 1 to 64 characters of `a-z`, `0-9`, `.`, `_` and `-` after trimming and lowering the case; returns the result.
pub fn username(value: &str) -> Result<String, Error> {
    let username = value.trim().to_lowercase();
    let valid = (1..=64).contains(&username.len())
        && username.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'));
    if valid {
        Ok(username)
    } else {
        Err(Error::bad_request("invalid_username", "a username has 1 to 64 characters of a-z, 0-9, '.', '_' and '-'"))
    }
}

/// 1 to 100 characters after trimming, without control characters; returns the trimmed text. `code` names the field.
pub fn display_name(value: &str, code: &'static str) -> Result<String, Error> {
    let name = value.trim();
    let length = name.chars().count();
    if (1..=100).contains(&length) && !name.chars().any(char::is_control) {
        Ok(name.to_owned())
    } else {
        Err(Error::bad_request(code, "a name has 1 to 100 characters and no control characters"))
    }
}

/// The name of a version of a photo, trimmed: 1 to 80 characters without control characters.
pub fn version_name(value: &str) -> Result<String, Error> {
    let name = value.trim();
    if (1..=MAX_VERSION_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control) {
        Ok(name.to_owned())
    } else {
        Err(Error::bad_request(
            "invalid_version_name",
            "the name of a version has 1 to 80 characters and no control characters",
        ))
    }
}

/// The name a guest gives, of 1 to 100 characters without those that [`plain`] takes out. What is left shows something.
pub fn guest_name(value: &str) -> Result<String, Error> {
    let name = plain(value);
    let name = name.trim();
    let shows = |c: char| !c.is_whitespace() && !JOINERS.contains(&c);
    if name.chars().count() <= 100 && name.chars().any(shows) {
        Ok(name.to_owned())
    } else {
        Err(Error::bad_request("invalid_guest_name", "a name has 1 to 100 characters"))
    }
}

/// These join or part letters in some scripts and emoji, so names keep them.
const JOINERS: [char; 2] = ['\u{200c}', '\u{200d}'];

/// The text of a stranger without control characters and without those that show nothing or turn the direction of the
/// text around them, which would let it pass for something else.
pub fn plain(value: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180b}'..='\u{180f}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e0fff}')
    };
    value.chars().filter(|c| !hidden(*c)).collect()
}

/// 10 to 1024 bytes. The upper bound keeps hashing cheap to reject.
pub fn password(value: &str) -> Result<(), Error> {
    if (10..=1024).contains(&value.len()) {
        Ok(())
    } else {
        Err(Error::bad_request("invalid_password", "a password has 10 to 1024 bytes"))
    }
}

#[cfg(test)]
mod tests {
    use super::{display_name, guest_name, password, username, version_name};

    #[test]
    fn usernames_are_lowered_and_restricted() {
        assert_eq!(username("Anna.Maria_B-2").ok(), Some("anna.maria_b-2".to_owned()));
        assert_eq!(username(" Anna\t").ok(), Some("anna".to_owned()));
        assert_eq!(username("a").ok(), Some("a".to_owned()));
        assert_eq!(username(&"a".repeat(64)).ok(), Some("a".repeat(64)));
        for invalid in ["", "  ", "an na", "anna@home", "änna", "ÄNNA", "anna/..", "\u{0130}"] {
            assert!(username(invalid).is_err(), "{invalid:?}");
        }
        assert!(username(&"a".repeat(65)).is_err());
    }

    #[test]
    fn names_are_trimmed_and_counted_in_characters() {
        assert_eq!(display_name("  Anna Müller  ", "invalid_name").ok(), Some("Anna Müller".to_owned()));
        assert_eq!(display_name(&"ü".repeat(100), "invalid_name").ok(), Some("ü".repeat(100)));
        assert!(display_name(&"ü".repeat(101), "invalid_name").is_err());
        assert!(display_name("   ", "invalid_name").is_err());
        assert!(display_name("Anna\nMüller", "invalid_name").is_err());
        assert!(display_name("Anna\u{0}", "invalid_name").is_err());
    }

    #[test]
    fn versions_have_shorter_names() {
        assert_eq!(version_name(" Schwarzweiß\n").ok(), Some("Schwarzweiß".to_owned()));
        assert_eq!(version_name(&"ß".repeat(80)).ok(), Some("ß".repeat(80)));
        for invalid in ["", " \t", "a\u{0}b", "a\nb", &"ß".repeat(81)] {
            assert!(version_name(invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn names_of_guests_show_something_and_hide_nothing() {
        for (given, kept) in [
            ("  Tante Müller\n", "Tante Müller"),
            ("Ben\u{202e}anna\u{0}", "Benanna"),
            ("\u{200b}Zo\u{ad}e\u{feff}", "Zoe"),
            ("<b>Ben</b>", "<b>Ben</b>"),
            ("می\u{200c}خواهم", "می\u{200c}خواهم"),
            ("👩\u{200d}👧", "👩\u{200d}👧"),
        ] {
            assert_eq!(guest_name(given).ok().as_deref(), Some(kept), "{given:?}");
        }
        assert!(guest_name(&"ü".repeat(100)).is_ok());
        for invalid in ["", " \t\n", "\u{202e}\u{200b}", "\u{200d}", "\u{3164}", "\u{2800}", &"ü".repeat(101)] {
            assert!(guest_name(invalid).is_err(), "{invalid:?}");
        }
    }

    #[test]
    fn passwords_are_counted_in_bytes() {
        assert!(password("0123456789").is_ok());
        assert!(password("012345678").is_err());
        assert!(password("üüüüü").is_ok(), "five characters, ten bytes");
        assert!(password(&"a".repeat(1024)).is_ok());
        assert!(password(&"a".repeat(1025)).is_err());
    }
}
