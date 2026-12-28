//! What a caption may be, wherever it comes from.

/// The longest caption, in characters.
pub const MAX: usize = 2000;

/// The caption as Elea takes it from a file, and whether its end is missing.
pub fn fitting(caption: &str) -> (String, bool) {
    let caption: String = caption.chars().filter(|&c| !c.is_control() || c == '\n' || c == '\t').collect();
    let caption = caption.trim();
    let end = caption.char_indices().nth(MAX).map(|(end, _)| end);
    (caption[..end.unwrap_or(caption.len())].trim_end().to_owned(), end.is_some())
}

#[cfg(test)]
mod tests {
    use super::fitting;

    #[test]
    fn captions_are_cleaned_and_cut() {
        assert_eq!(fitting(" Am\r\nStrand\u{7} "), ("Am\nStrand".to_owned(), false));
        let (cut, is_cut) = fitting(&"ä".repeat(2001));
        assert_eq!((cut.chars().count(), is_cut), (2000, true));
        assert!(!fitting(&"ä".repeat(2000)).1);
    }
}
