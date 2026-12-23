//! The looks every client has.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use elea_protocol::Adjustments;

/// The settings of the built-in looks by their keys, which edits hold. Clients offer them in the order of
/// `looks.json`. What a look does never changes once it is released; a better one gets another key.
#[must_use]
pub fn built_in_looks() -> &'static BTreeMap<String, Adjustments> {
    static LOOKS: LazyLock<BTreeMap<String, Adjustments>> = LazyLock::new(|| {
        #[expect(clippy::expect_used, reason = "a test reads the same bytes")]
        serde_json::from_str(include_str!("../looks.json")).expect("looks.json is valid")
    });
    &LOOKS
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
}
