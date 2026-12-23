//! Comparing names and words without regard to how they are written.

use icu_normalizer::DecomposingNormalizerBorrowed;

/// A text as it is compared: without case, accents and apostrophes, and with one space for whatever separates words.
pub fn folded(text: &str) -> String {
    let mut folded = String::with_capacity(text.len());
    let mut separated = false;
    for char in DecomposingNormalizerBorrowed::new_nfkd().normalize_iter(text.chars()).flat_map(char::to_lowercase) {
        match char {
            '\'' | '’' | '‘' | '`' | '´' | '\u{2b0}'..='\u{36f}' | '\u{3099}' | '\u{309a}' => continue,
            _ if !char.is_alphanumeric() => {
                separated = !folded.is_empty();
                continue;
            }
            _ => {}
        }
        if separated {
            folded.push(' ');
            separated = false;
        }
        match char {
            'ß' => folded.push_str("ss"),
            'æ' => folded.push_str("ae"),
            'œ' => folded.push_str("oe"),
            'þ' => folded.push_str("th"),
            'ø' => folded.push('o'),
            'ł' => folded.push('l'),
            'đ' | 'ð' => folded.push('d'),
            'ħ' => folded.push('h'),
            'ı' => folded.push('i'),
            _ => folded.push(char),
        }
    }
    folded
}

#[cfg(test)]
mod tests {
    use super::folded;

    #[test]
    fn only_letters_and_digits_count() {
        for (text, expected) in [
            ("Straße", "strasse"),
            ("STRASSE", "strasse"),
            ("Käse Öl über", "kase ol uber"),
            ("Ka\u{308}se", "kase"),
            ("Łódź, Šiauliai & Þingvellir", "lodz siauliai thingvellir"),
            ("L'Aquila / l’aquila", "laquila laquila"),
            ("12,99 €", "12 99"),
            ("  -- ", ""),
            ("ﬁnden", "finden"),
            ("東京 がぱ", "東京 かは"),
        ] {
            assert_eq!(folded(text), expected, "{text}");
        }
    }
}
