//! What the text of a QR code says and where it leads. Whoever made the code chose it, so an app shows all of it before
//! it opens anything. The web app does the same in `code-text.ts`; `cases.json` holds both to it.

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use url::{Host, Position, Url};

/// Longer ones, in UTF-16, are no address anybody can check by reading, and some browsers do not open them.
const MAX_ADDRESS: usize = 2048;

/// Where a QR code leads, as a browser goes there and not as the code writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// What comes before the host.
    pub before: String,
    /// The site it belongs to, with foreign letters in the form that cannot pass for others (`xn--…`).
    pub host: String,
    pub after: String,
    /// Whether the host has letters of other alphabets.
    pub is_foreign: bool,
}

impl Address {
    #[must_use]
    pub fn href(&self) -> String {
        [self.before.as_str(), &self.host, &self.after].concat()
    }
}

/// A part of a text, or the number of a character that would not show, such as `U+202E`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub is_hidden: bool,
}

/// The page a code leads to; none for any other text, which is never to be opened.
#[must_use]
pub fn address_in(text: &str) -> Option<Address> {
    let written = text.trim_matches(is_blank);
    let is_web = ["http://", "https://"]
        .iter()
        .any(|scheme| written.get(..scheme.len()).is_some_and(|start| start.eq_ignore_ascii_case(scheme)));
    if !is_web
        || written.encode_utf16().count() > MAX_ADDRESS
        || written.contains(|character| is_blank(character) || is_invisible(character))
    {
        return None;
    }
    let url = Url::parse(written).ok()?;
    let is_foreign = match url.host()? {
        Host::Domain(domain) => domain.split('.').any(|label| label.starts_with("xn--")),
        Host::Ipv4(_) | Host::Ipv6(_) => false,
    };
    Some(Address {
        before: url[..Position::BeforeHost].to_owned(),
        host: url[Position::BeforeHost..Position::AfterPort].to_owned(),
        after: url[Position::AfterPort..].to_owned(),
        is_foreign,
    })
}

/// The text in pieces, so that what would not show can be set off. Lines and tabs stay as they are.
#[must_use]
pub fn visible_pieces(text: &str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    for character in text.replace("\r\n", "\n").chars() {
        if !matches!(character, '\n' | '\t') && is_invisible(character) {
            pieces.push(Piece { text: format!("U+{:04X}", u32::from(character)), is_hidden: true });
        } else if let Some(last) = pieces.last_mut().filter(|last| !last.is_hidden) {
            last.text.push(character);
        } else {
            pieces.push(Piece { text: character.into(), is_hidden: false });
        }
    }
    pieces
}

/// Control and format characters, line separators and blanks that show as nothing, or turn the text around them.
fn is_invisible(character: char) -> bool {
    matches!(character, '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}' | '\u{2800}')
        || matches!(
            CodePointMapData::<GeneralCategory>::new().get(character),
            GeneralCategory::Control
                | GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        )
}

/// What JavaScript takes for white space, by which the web app reads the text.
fn is_blank(character: char) -> bool {
    character == '\u{FEFF}' || (character != '\u{85}' && character.is_whitespace())
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Cases {
        addresses: Vec<AddressCase>,
        others: Vec<String>,
        texts: Vec<TextCase>,
    }

    #[derive(Deserialize)]
    struct AddressCase {
        text: String,
        before: String,
        host: String,
        after: String,
        #[serde(default)]
        foreign: bool,
    }

    #[derive(Deserialize)]
    struct TextCase {
        text: String,
        pieces: Vec<PieceCase>,
    }

    #[derive(Deserialize)]
    struct PieceCase {
        text: String,
        #[serde(default)]
        hidden: bool,
    }

    fn cases() -> Cases {
        serde_json::from_str(include_str!("../cases.json")).expect("the cases")
    }

    #[test]
    fn tells_the_host_from_what_looks_like_one() {
        for AddressCase { text, before, host, after, foreign } in cases().addresses {
            let href = format!("{before}{host}{after}");
            let address = address_in(&text).unwrap_or_else(|| panic!("{text:?} is an address"));
            assert_eq!(address, Address { before, host, after, is_foreign: foreign }, "{text:?}");
            assert_eq!(address.href(), href);
            assert_eq!(address_in(&href), Some(address), "opening it leads to the same");
        }
    }

    #[test]
    fn leads_to_nothing_but_pages() {
        for text in cases().others {
            assert_eq!(address_in(&text), None, "{text:?}");
        }
    }

    #[test]
    fn an_address_nobody_can_check_is_none() {
        let start = "https://example.org/";
        let of = |length: usize| format!("{start}{}", "a".repeat(length - start.len()));
        assert!(address_in(&of(MAX_ADDRESS)).is_some());
        assert_eq!(address_in(&of(MAX_ADDRESS + 1)), None);
        // Each is one character, but two in UTF-16.
        assert_eq!(address_in(&format!("{start}{}", "🎉".repeat(1015))), None);
    }

    #[test]
    fn shows_what_would_not_show() {
        for TextCase { text, pieces } in cases().texts {
            let expected: Vec<_> =
                pieces.into_iter().map(|PieceCase { text, hidden }| Piece { text, is_hidden: hidden }).collect();
            assert_eq!(visible_pieces(&text), expected, "{text:?}");
        }
    }
}
