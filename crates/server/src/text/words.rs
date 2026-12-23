//! The words of a photo as a search compares them.

use super::Line;
use crate::folding::folded;

/// The most groups of digits read as one number, more than an IBAN has.
const MAX_GROUPS: usize = 12;

/// A part of a word that a search compares as a whole: folded, without what separates it from the next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Token {
    pub text: String,
    /// The line and the word in it that it is from.
    pub line: usize,
    pub word: usize,
}

/// Tokens somebody may write as one: `DE89 3704`, `Müller-Straße` or a word that goes on in the next line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Joined {
    pub text: String,
    /// The first of the tokens; those after it follow until the text is complete.
    pub first: usize,
}

/// The words of a photo for the full-text index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indexed {
    /// The words as they are read.
    pub words: String,
    /// What some of them make together.
    pub joined: String,
}

/// What the full-text index gets of `lines`, nothing when they hold no word.
pub fn indexed(lines: &[Line]) -> Option<Indexed> {
    let tokens = tokens(lines);
    let joined = joined(lines, &tokens);
    let text = |parts: Vec<&str>| parts.join(" ");
    (!tokens.is_empty()).then(|| Indexed {
        words: text(tokens.iter().map(|token| token.text.as_str()).collect()),
        joined: text(joined.iter().map(|joined| joined.text.as_str()).collect()),
    })
}

/// What the full-text index gets of a caption, a file name or a camera, nothing when it holds no word.
pub fn words_of(text: &str) -> Option<String> {
    indexed(&Line::rows(text))
        .map(|Indexed { words, joined }| if joined.is_empty() { words } else { words + " " + &joined })
}

/// The tokens of a text without lines.
pub(super) fn split(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for part in folded(text).split(' ') {
        let mut token = String::new();
        for character in part.chars() {
            if stands_alone(character) {
                tokens.extend((!token.is_empty()).then(|| std::mem::take(&mut token)));
                tokens.push(character.to_string());
            } else {
                token.push(character);
            }
        }
        tokens.extend((!token.is_empty()).then_some(token));
    }
    tokens
}

/// Whether a character is of a script that puts no space between words: Japanese and Chinese. Each is a token then,
/// and a word several in a row.
fn stands_alone(character: char) -> bool {
    matches!(character, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

pub(super) fn tokens(lines: &[Line]) -> Vec<Token> {
    let mut tokens = Vec::new();
    for (line, content) in lines.iter().enumerate() {
        for (word, text) in content.text.split_whitespace().enumerate() {
            tokens.extend(split(text).into_iter().map(|text| Token { text, line, word }));
        }
    }
    tokens
}

pub(super) fn has_digit(text: &str) -> bool {
    text.contains(|character: char| character.is_ascii_digit())
}

pub(super) fn joined(lines: &[Line], tokens: &[Token]) -> Vec<Joined> {
    let mut joined = Vec::new();
    let mut join = |parts: &[Token], first: usize| {
        if parts.len() > 1 {
            joined.push(Joined { text: parts.iter().map(|token| token.text.as_str()).collect(), first });
        }
    };
    let mut start = 0;
    for run in tokens.chunk_by(|a, b| a.line == b.line && has_digit(&a.text) && has_digit(&b.text)) {
        // From each group on, as the first one may be a label or belong to another number.
        for from in 0..run.len() {
            join(&run[from..(from + MAX_GROUPS).min(run.len())], start + from);
        }
        start += run.len();
    }
    start = 0;
    for word in tokens.chunk_by(|a, b| (a.line, a.word) == (b.line, b.word)) {
        // Those of digits alone are among the runs.
        if !word.iter().all(|token| has_digit(&token.text)) {
            join(word, start);
        }
        start += word.len();
        let line = &lines[word[0].line];
        let ends = tokens.get(start).is_some_and(|next| next.line == word[0].line + 1 && !lines[next.line].goes_on);
        if ends && line.text.ends_with(['-', '\u{ad}', '\u{2010}']) {
            join(&tokens[start - 1..=start], start - 1);
        }
    }
    joined
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Lines of these texts one below the other, with their words spread evenly.
    pub fn lines(texts: &[&str]) -> Vec<Line> {
        texts
            .iter()
            .map(|text| {
                let count = u32::try_from(text.split_whitespace().count()).expect("few");
                let at = |word: u32| f64::from(word) / f64::from(count);
                Line {
                    text: (*text).to_owned(),
                    confidence: 0.9,
                    corners: [[0.0, 0.0], [1.0, 0.0], [1.0, 0.1], [0.0, 0.1]],
                    words: (0..count).map(|word| [at(word), at(word + 1)]).collect(),
                    goes_on: false,
                }
            })
            .collect()
    }

    fn joined_of(texts: &[&str]) -> Vec<String> {
        let lines = lines(texts);
        joined(&lines, &tokens(&lines)).into_iter().map(|joined| joined.text).collect()
    }

    #[test]
    fn words_are_folded_and_numbers_are_split_at_their_signs() {
        let index = indexed(&lines(&["Käse, Größe: 12,99 €", "東京ABC"])).expect("words");
        assert_eq!(index.words, "kase grosse 12 99 東 京 abc");
        assert_eq!(indexed(&lines(&["€ --", "*"])), None);
        assert_eq!(indexed(&[]), None);
    }

    #[test]
    fn names_are_found_by_their_parts_and_as_a_whole() {
        assert_eq!(words_of("IMG_1234.HEIC").as_deref(), Some("img 1234 heic img1234heic"));
        assert_eq!(words_of("FUJIFILM X-T5").as_deref(), Some("fujifilm x t5 xt5"));
        assert_eq!(words_of("Größe\n\nzwei").as_deref(), Some("grosse zwei"));
        assert_eq!((words_of(""), words_of(" – \n")), (None, None));
    }

    #[test]
    fn groups_of_digits_make_one_number_from_each_of_them_on() {
        assert_eq!(joined_of(&["IBAN: DE89 3704 0044"]), ["de8937040044", "37040044"]);
        assert_eq!(joined_of(&["Tel. 0721/9134 20"]), ["0721913420", "913420"]);
        assert_eq!(joined_of(&["12", "34"]), Vec::<String>::new(), "each line for itself");
        let long = vec!["1"; 40].join(" ");
        assert!(joined_of(&[&long]).iter().all(|number| number.len() <= MAX_GROUPS));
    }

    #[test]
    fn words_with_signs_inside_are_also_one() {
        assert_eq!(joined_of(&["E-Mail an info@example.org"]), ["email", "infoexampleorg"]);
        assert_eq!(joined_of(&["Super-8-Film"]), ["super8film"]);
    }

    #[test]
    fn a_word_that_goes_on_in_the_next_line_is_whole() {
        assert_eq!(joined_of(&["die Kranken-", "versicherung zahlt"]), ["krankenversicherung"]);
        assert_eq!(joined_of(&["die Kranken-"]), Vec::<String>::new());
        assert_eq!(joined_of(&["die Kranken-", "–"]), Vec::<String>::new());
        let mut row = lines(&["Kranken-", "versicherung"]);
        row[1].goes_on = true;
        assert_eq!(joined(&row, &tokens(&row)), [], "it stands beside, not below");
    }
}
