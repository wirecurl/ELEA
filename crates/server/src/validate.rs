//! Validation of account fields at the API boundary.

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
    use super::{display_name, password, username};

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
    fn passwords_are_counted_in_bytes() {
        assert!(password("0123456789").is_ok());
        assert!(password("012345678").is_err());
        assert!(password("üüüüü").is_ok(), "five characters, ten bytes");
        assert!(password(&"a".repeat(1024)).is_ok());
        assert!(password(&"a".repeat(1025)).is_err());
    }
}
