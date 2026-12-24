//! The looks every client has.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::LazyLock;

use elea_protocol::Adjustments;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, Visitor};

const LOOKS: &str = include_str!("../looks.json");

/// The settings of the built-in looks by their keys, which edits hold. What a look does never changes once it is
/// released; a better one gets another key.
#[must_use]
pub fn built_in_looks() -> &'static BTreeMap<String, Adjustments> {
    static PARSED: LazyLock<BTreeMap<String, Adjustments>> = LazyLock::new(|| {
        #[expect(clippy::expect_used, reason = "a test reads the same bytes")]
        serde_json::from_str(LOOKS).expect("looks.json is valid")
    });
    &PARSED
}

/// The keys of the built-in looks in the order clients offer them, which is that of `looks.json`.
#[must_use]
pub fn built_in_look_keys() -> &'static [String] {
    static PARSED: LazyLock<Keys> = LazyLock::new(|| {
        #[expect(clippy::expect_used, reason = "a test reads the same bytes")]
        serde_json::from_str(LOOKS).expect("looks.json is valid")
    });
    &PARSED.0
}

/// The keys of an object as they follow each other.
struct Keys(Vec<String>);

impl<'de> Deserialize<'de> for Keys {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Object;

        impl<'de> Visitor<'de> for Object {
            type Value = Keys;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Keys, A::Error> {
                let mut keys = Vec::new();
                while let Some((key, IgnoredAny)) = fields.next_entry()? {
                    keys.push(key);
                }
                Ok(Keys(keys))
            }
        }

        deserializer.deserialize_map(Object)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_look_has_valid_settings_of_its_own() {
        assert!(!built_in_looks().is_empty());
        for (name, look) in built_in_looks() {
            assert!(look.is_valid() && !look.is_neutral() && look.look.is_none(), "{name}");
            assert!(name.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-'), "{name}");
        }
    }

    #[test]
    fn looks_are_offered_in_the_order_of_the_file() {
        let keys = built_in_look_keys();
        assert_eq!(keys.first().map(String::as_str), Some("clear"));
        assert_eq!(keys.len(), built_in_looks().len());
        assert!(keys.iter().all(|key| built_in_looks().contains_key(key)) && !keys.is_sorted());
    }
}
