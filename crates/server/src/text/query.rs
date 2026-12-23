//! A search text as it is looked for in the words of photos.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::Line;
use super::words::{Joined, Token, has_digit, joined, split, tokens};

/// The most words of a search text that are looked for; the rest hardly tells more.
const MAX_TERMS: usize = 16;
/// Shorter ones are only looked for as whole words.
const MIN_BEGINNING: usize = 3;
/// How a German keyboard without umlauts writes them, and how they are folded.
const UMLAUTS: [(&str, &str); 3] = [("ae", "a"), ("oe", "o"), ("ue", "u")];

/// What a photo has to say to be found: every term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query {
    terms: Vec<Term>,
}

/// A word, or several that are groups of one number.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Term {
    words: Vec<Word>,
    /// The groups in one, which is as good as all of `words`.
    whole: Option<String>,
}

/// The ways a word may be written, each as the tokens that follow each other.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Word(Vec<Vec<String>>);

impl Query {
    /// What `text` looks for, nothing when it holds no letter or digit.
    pub fn new(text: &str) -> Option<Self> {
        let words: Vec<Word> = text.split_whitespace().filter_map(Word::new).take(MAX_TERMS).collect();
        let terms: Vec<Term> = words
            .chunk_by(|a, b| a.is_number() && b.is_number())
            .map(|words| Term {
                whole: (words.len() > 1).then(|| words.iter().map(Word::joined).collect()),
                words: words.to_vec(),
            })
            .collect();
        (!terms.is_empty()).then_some(Self { terms })
    }

    /// The query for the full-text index, for whole words or also for those that begin like the ones looked for.
    ///
    /// Tokens hold only letters and digits, so none can leave its quotes.
    pub fn expression(&self, beginnings: bool) -> String {
        let end = |length: usize| if beginnings && length >= MIN_BEGINNING { "*" } else { "" };
        let word = |word: &Word| {
            let mut ways = Vec::new();
            for tokens in &word.0 {
                let end = end(length(tokens));
                if tokens.len() > 1 {
                    ways.push(format!("words : \"{}\"{end}", tokens.join(" ")));
                }
                ways.push(format!("\"{}\"{end}", tokens.concat()));
            }
            format!("({})", ways.join(" OR "))
        };
        let mut expression = String::new();
        for term in &self.terms {
            if !expression.is_empty() {
                expression.push_str(" AND ");
            }
            let words = term.words.iter().map(word).collect::<Vec<_>>().join(" AND ");
            // Writing to a string cannot fail.
            let _ = match &term.whole {
                Some(whole) => write!(expression, "(({words}) OR \"{whole}\"{})", end(whole.chars().count())),
                None => write!(expression, "{words}"),
            };
        }
        expression
    }

    /// The words of `lines` that are looked for or begin like it, as the numbers of the line and the word in it.
    pub fn found(&self, lines: &[Line]) -> BTreeSet<(usize, usize)> {
        let tokens = tokens(lines);
        let joined = joined(lines, &tokens);
        let mut found = BTreeSet::new();
        for term in &self.terms {
            for way in term.words.iter().flat_map(|word| &word.0) {
                for start in 0..tokens.len() {
                    if follow(&tokens[start..], way) {
                        found.extend(tokens[start..start + way.len()].iter().map(|token| (token.line, token.word)));
                    }
                }
                mark(&way.concat(), &joined, &tokens, &mut found);
            }
            if let Some(whole) = &term.whole {
                mark(whole, &joined, &tokens, &mut found);
            }
        }
        found
    }
}

impl Word {
    fn new(text: &str) -> Option<Self> {
        let folded = split(text);
        if folded.is_empty() {
            return None;
        }
        let mut ways = vec![folded];
        let mut add = |way: Vec<String>| {
            if !ways.contains(&way) {
                ways.push(way);
            }
        };
        let mut spelled = text.to_lowercase();
        for (umlaut, letters) in [('ä', "ae"), ('ö', "oe"), ('ü', "ue")] {
            spelled = spelled.replace(umlaut, letters);
        }
        add(split(&spelled));
        add(split(text).iter().map(|token| without_spelled_umlauts(token)).collect());
        Some(Self(ways))
    }

    fn is_number(&self) -> bool {
        self.0[0].iter().all(|token| has_digit(token))
    }

    fn joined(&self) -> String {
        self.0[0].concat()
    }
}

/// `Kaese` as `Käse` is folded. After another vowel or a q the letters are no umlaut: `neue`, `Quelle`.
fn without_spelled_umlauts(token: &str) -> String {
    let mut rest = token;
    let mut folded = String::with_capacity(token.len());
    while let Some(first) = rest.chars().next() {
        let spelled = UMLAUTS.iter().find(|(letters, _)| rest.starts_with(letters));
        match spelled {
            Some((letters, letter)) if !folded.ends_with(['a', 'e', 'o', 'u', 'q']) => {
                folded.push_str(letter);
                rest = &rest[letters.len()..];
            }
            _ => {
                folded.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
    }
    folded
}

fn length(tokens: &[String]) -> usize {
    tokens.iter().map(|token| token.chars().count()).sum()
}

/// Whether `token` is `wanted` or, when that is long enough, begins with it.
fn begins(token: &str, wanted: &str, length: usize) -> bool {
    token == wanted || (length >= MIN_BEGINNING && token.starts_with(wanted))
}

/// Whether `tokens` start with those of `way`, the last of which may go on.
fn follow(tokens: &[Token], way: &[String]) -> bool {
    let Some((last, others)) = way.split_last() else {
        return false;
    };
    tokens.len() >= way.len()
        && others.iter().zip(tokens).all(|(wanted, token)| *wanted == token.text)
        && begins(&tokens[others.len()].text, last, length(way))
}

/// Marks the words that are `wanted`, alone or together.
fn mark(wanted: &str, joined: &[Joined], tokens: &[Token], found: &mut BTreeSet<(usize, usize)>) {
    let length = wanted.chars().count();
    let alone = tokens.iter().filter(|token| begins(&token.text, wanted, length));
    found.extend(alone.map(|token| (token.line, token.word)));
    for joined in joined.iter().filter(|joined| begins(&joined.text, wanted, length)) {
        let mut open = wanted.len();
        for token in &tokens[joined.first..] {
            found.insert((token.line, token.word));
            open = open.saturating_sub(token.text.len());
            if open == 0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::words::tests::lines;
    use super::*;

    /// The words of `texts` a search for `text` marks.
    fn marked(text: &str, texts: &[&str]) -> Vec<String> {
        let lines = lines(texts);
        let found = Query::new(text).expect("a query").found(&lines);
        found
            .into_iter()
            .map(|(line, word)| lines[line].text.split_whitespace().nth(word).expect("a word").to_owned())
            .collect()
    }

    #[test]
    fn nothing_but_signs_looks_for_nothing() {
        for text in ["", "  ", "€ - …", "\"", "*"] {
            assert_eq!(Query::new(text), None, "{text:?}");
        }
    }

    #[test]
    fn expressions_hold_letters_and_digits_in_quotes() {
        let expression = |text: &str, beginnings| Query::new(text).expect("a query").expression(beginnings);

        assert_eq!(expression("Haus", false), "(\"haus\")");
        assert_eq!(expression("Haus am", true), "(\"haus\"*) AND (\"am\")");
        assert_eq!(expression("12,99", true), "(words : \"12 99\"* OR \"1299\"*)");
        assert_eq!(expression("Käse", false), "(\"kase\" OR \"kaese\")");
        assert_eq!(expression("Kaese", false), "(\"kaese\" OR \"kase\")");
        assert_eq!(expression("DE89 3704", true), "(((\"de89\"*) AND (\"3704\"*)) OR \"de893704\"*)");
        assert_eq!(
            expression("a\" OR words:* NEAR(b", false),
            "(\"a\") AND (\"or\") AND (\"words\") AND (words : \"near b\" OR \"nearb\")"
        );
        assert_eq!(expression(&"x ".repeat(300), false).matches("AND").count(), MAX_TERMS - 1);
    }

    #[test]
    fn umlauts_are_found_however_they_are_written() {
        for (text, on_photo) in [
            ("käse", "KASE"),
            ("käse", "Kaese"),
            ("Kaese", "Käse"),
            ("strasse", "Straße"),
            ("Straße", "STRASSE"),
            ("cafe", "Café"),
            ("Muel", "Müllerstraße"),
        ] {
            assert_eq!(marked(text, &[on_photo]), [on_photo], "{text}");
        }
        assert_eq!(marked("neue", &["neu", "Quelle"]), Vec::<String>::new());
        assert_eq!(without_spelled_umlauts("quelle"), "quelle");
        assert_eq!(without_spelled_umlauts("aeoeue"), "aoeue");
    }

    #[test]
    fn beginnings_count_from_three_letters_on() {
        assert_eq!(marked("Rech", &["Rechnung", "Berechnung"]), ["Rechnung"]);
        assert_eq!(marked("Re", &["Rechnung", "re"]), ["re"]);
        assert_eq!(marked("12,9", &["12,99", "12"]), ["12,99"]);
    }

    #[test]
    fn numbers_are_found_whole_and_in_groups() {
        let iban = ["IBAN: DE89 3704 0044 0532 0130 00"];
        assert_eq!(marked("DE89370400440532013000", &iban), ["DE89", "3704", "0044", "0532", "0130", "00"]);
        assert_eq!(marked("DE89 3704", &iban), ["DE89", "3704"]);
        assert_eq!(marked("370400", &iban), ["3704", "0044"]);
        assert_eq!(marked("DE89 3704", &["DE89370400440532013000"]), ["DE89370400440532013000"]);
        assert_eq!(marked("0721 9134 20", &["0721/913420"]), ["0721/913420"]);
        assert_eq!(marked("12,99", &["SUMME 12,99 EUR"]), ["12,99"]);
        assert_eq!(marked("12.99", &["12,99"]), ["12,99"]);
    }

    #[test]
    fn a_word_broken_at_the_end_of_a_line_is_found_whole() {
        assert_eq!(
            marked("Krankenversicherung", &["die Kranken-", "versicherung zahlt"]),
            ["Kranken-", "versicherung"]
        );
        assert_eq!(marked("E-Mail", &["Email"]), ["Email"]);
        assert_eq!(marked("Email", &["E-Mail"]), ["E-Mail"]);
    }

    #[test]
    fn scripts_without_spaces_are_found_inside_a_line() {
        assert_eq!(marked("京都", &["東京都庁"]), ["東京都庁"]);
        assert_eq!(marked("都京", &["東京都庁"]), Vec::<String>::new());
    }
}
