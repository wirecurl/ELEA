//! The text by which an asset was found, for the results of a search.

use std::collections::BTreeSet;

use elea_protocol::{FoundIn, FoundPart, FoundRow};

use super::{Line, Query};

/// How many rows are shown of a text.
const ROWS: usize = 3;
/// How many words of a row are shown, and how many of them may stand before the first one found.
const WORDS: usize = 12;
const BEFORE: usize = 3;

/// The first rows of `lines`, which are from `source`, with something `query` looks for.
pub fn excerpt(query: &Query, source: FoundIn, lines: &[Line]) -> Vec<FoundRow> {
    parts(query, lines).into_iter().map(|parts| FoundRow { source, parts }).collect()
}

/// The first rows of `lines` with something `query` looks for.
pub fn parts(query: &Query, lines: &[Line]) -> Vec<Vec<FoundPart>> {
    let found = query.found(lines);
    let numbered: Vec<(usize, &Line)> = lines.iter().enumerate().collect();
    numbered.chunk_by(|_, (_, next)| next.goes_on).filter_map(|row| shortened(row, &found)).take(ROWS).collect()
}

/// A row around the first word found in it, nothing when there is none.
fn shortened(row: &[(usize, &Line)], found: &BTreeSet<(usize, usize)>) -> Option<Vec<FoundPart>> {
    let words: Vec<(&str, bool)> = row
        .iter()
        .flat_map(|&(at, line)| {
            line.text.split_whitespace().enumerate().map(move |(word, text)| (text, found.contains(&(at, word))))
        })
        .collect();
    let first = words.iter().position(|(_, found)| *found)?;
    let start = if words.len() <= WORDS { 0 } else { first.saturating_sub(BEFORE).min(words.len() - WORDS) };
    let shown = &words[start..(start + WORDS).min(words.len())];
    let mut parts: Vec<FoundPart> = Vec::new();
    let mut add = |text: &str, found: bool| match parts.last_mut() {
        Some(part) if part.found == found => part.text.push_str(text),
        _ => parts.push(FoundPart { text: text.to_owned(), found }),
    };
    if start > 0 {
        add("… ", false);
    }
    let mut before = None;
    for &(text, found) in shown {
        if let Some(before) = before {
            // The space between two found words belongs to them.
            add(" ", before && found);
        }
        add(text, found);
        before = Some(found);
    }
    if start + shown.len() < words.len() {
        add(" …", false);
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::super::words::tests::lines;
    use super::*;

    /// The rows found for `text` in `texts`, with what was found in brackets.
    fn rows(text: &str, lines: &[Line]) -> Vec<String> {
        excerpt(&Query::new(text).expect("a query"), FoundIn::Photo, lines)
            .into_iter()
            .map(|row| {
                let part = |part: FoundPart| if part.found { format!("[{}]", part.text) } else { part.text };
                row.parts.into_iter().map(part).collect()
            })
            .collect()
    }

    #[test]
    fn a_row_shows_what_stands_beside_what_was_found() {
        let mut receipt = lines(&["EDEKA Bäuerle", "SUMME", "EUR 25,79", "Girocard", "25,79"]);
        receipt[2].goes_on = true;
        receipt[4].goes_on = true;
        assert_eq!(rows("25,79", &receipt), ["SUMME EUR [25,79]", "Girocard [25,79]"]);
        assert_eq!(rows("summe eur", &receipt), ["[SUMME EUR] 25,79"]);
        assert_eq!(rows("Netto", &receipt), Vec::<String>::new());
    }

    #[test]
    fn long_rows_are_cut_around_the_first_find() {
        let long = "a b c d e f g haus i j k l m n o p q r s t";
        assert_eq!(rows("haus", &lines(&[long])), ["… e f g [haus] i j k l m n o p …"]);
        assert_eq!(rows("t", &lines(&[long])), ["… i j k l m n o p q r s [t]"]);
        assert_eq!(rows("a", &lines(&[long])), ["[a] b c d e f g haus i j k l …"]);
    }

    #[test]
    fn a_few_rows_say_enough() {
        assert_eq!(rows("haus", &lines(&["haus"; 9])).len(), ROWS);
    }
}
