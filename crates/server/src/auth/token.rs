//! Bearer secrets: session cookies, device tokens and invitation links. Only their SHA-256 is stored, so a leaked
//! database does not let anyone sign in.

use std::fmt;

use base64ct::{Base64UrlUnpadded, Encoding};
use rusqlite::ToSql;
use rusqlite::types::Assign;
use sha2::{Digest, Sha256};

const BYTES: usize = 32;
/// The length of 32 bytes in unpadded base64url.
const LENGTH: usize = 43;

/// A secret token: 32 random bytes in unpadded base64url.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    /// A new token from the operating system's random number generator.
    pub fn generate() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; BYTES];
        getrandom::fill(&mut bytes)?;
        Ok(Self(Base64UrlUnpadded::encode_string(&bytes)))
    }

    /// Accepts only strings that [`Token::generate`] could have produced.
    pub fn parse(value: &str) -> Option<Self> {
        let mut bytes = [0; BYTES];
        let decoded = Base64UrlUnpadded::decode(value, &mut bytes).ok()?;
        (value.len() == LENGTH && decoded.len() == BYTES).then(|| Self(value.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn hash(&self) -> TokenHash {
        TokenHash(Sha256::digest(self.0.as_bytes()).into())
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(..)")
    }
}

/// The SHA-256 of a token, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenHash([u8; 32]);

impl ToSql for TokenHash {
    fn to_sql(&self, assign: Assign<'_>) -> rusqlite::Result<()> {
        self.0.to_sql(assign)
    }
}

#[cfg(test)]
mod tests {
    use super::{LENGTH, Token};

    #[test]
    fn generates_distinct_tokens_that_parse() {
        let first = Token::generate().expect("token");
        let second = Token::generate().expect("token");

        assert_ne!(first, second);
        assert_eq!(first.as_str().len(), LENGTH);
        assert_eq!(Token::parse(first.as_str()), Some(first.clone()));
        assert_eq!(first.hash(), Token::parse(first.as_str()).expect("token").hash());
        assert_ne!(first.hash(), second.hash());
    }

    #[test]
    fn rejects_anything_else() {
        let token = Token::generate().expect("token");
        let valid = token.as_str();
        for value in [
            "",
            "short",
            &valid[..LENGTH - 1],
            &format!("{valid}A"),
            &format!("{}=", &valid[..LENGTH - 1]),
            &format!("{}+", &valid[..LENGTH - 1]),
            &format!("{}/", &valid[..LENGTH - 1]),
            &format!("{} ", &valid[..LENGTH - 1]),
        ] {
            assert_eq!(Token::parse(value), None, "{value:?}");
        }
    }

    #[test]
    fn does_not_show_the_secret_in_debug_output() {
        let token = Token::generate().expect("token");

        assert!(!format!("{token:?}").contains(token.as_str()));
    }
}
