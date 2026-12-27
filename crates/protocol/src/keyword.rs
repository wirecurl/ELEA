//! What a keyword is, so the server and its clients agree on which are the same.

use icu_normalizer::ComposingNormalizerBorrowed;

/// The longest keyword, in characters.
pub const MAX_KEYWORD: usize = 100;

/// A keyword as it is written and as it is compared: without regard to case. In both its letters are composed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyword {
    pub name: String,
    pub key: String,
}

impl Keyword {
    /// From a text, whose spaces are tidied; `None` when it is empty, too long or has control characters in it.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let composed = ComposingNormalizerBorrowed::new_nfc();
        let name = composed.normalize(&text.split_whitespace().collect::<Vec<_>>().join(" ")).into_owned();
        if name.is_empty() || name.chars().count() > MAX_KEYWORD || name.contains(char::is_control) {
            return None;
        }
        // Lower case may take a letter apart again, as of an İ.
        let key = composed.normalize(&name.to_lowercase()).into_owned();
        Some(Self { name, key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_keyword_has_one_key_however_it_is_written() {
        let key = |text: &str| Keyword::new(text).map(|keyword| keyword.key);
        assert_eq!(key("Käse"), key("  KA\u{308}SE "));
        assert_eq!(key("İzmir"), key("I\u{307}ZMIR"));
        assert_ne!(key("Käse"), key("Kase"));
        assert_eq!(Keyword::new(" Am \t See ").map(|keyword| keyword.name).as_deref(), Some("Am See"));
    }

    #[test]
    fn what_cannot_be_a_keyword_is_none() {
        let long = "ä".repeat(MAX_KEYWORD);
        assert!(Keyword::new(&long).is_some());
        for text in ["", " \n ", "a\u{0}b", &format!("{long}x")] {
            assert_eq!(Keyword::new(text), None, "{text:?}");
        }
    }
}
