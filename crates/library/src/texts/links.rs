//! Pages, e-mail addresses and phone numbers in a line of text, found as the web and Android apps find them.

use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use reqwest::Url;

/// A link: which words of its line it is made of and where it leads, which is a page, `mailto:` or `tel:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TextLink {
    pub words: Range<usize>,
    pub address: String,
}

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"[\p{L}0-9._%+-]+@[\p{L}0-9-]+(?:\.[\p{L}0-9-]+)*\.\p{L}{2,}"));
/// A page without `www.` counts by its ending; others are too often two words without the space between them.
static PAGE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?i)(?<![\p{L}0-9@._-])(?:https?://[^\s]+|www\.[^\s]+\.[^\s]{2,}|",
        r"(?:[\p{L}0-9](?:[\p{L}0-9-]*[\p{L}0-9])?\.)+",
        r"(?:de|com|org|net|eu|at|ch|li|lu|fr|it|es|nl|be|dk|pl|cz|uk|info|io|app|dev|shop)",
        r"(?![\p{L}0-9@-]|\.\p{L})(?:/[^\s]*)?)",
    ))
});
static IBAN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?<![\p{L}0-9])[A-Z]{2}[0-9]{2}(?: ?[A-Z0-9]{4}){2,7}(?: ?[A-Z0-9]{1,4})?(?![\p{L}0-9])")
});
/// International, national as in most of Europe, and North American.
static PHONE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(concat!(
        r"(?<![\p{L}0-9.,:+/-])",
        r"(?:\+[0-9]|\(?0[0-9]|\([0-9]{3}\) ?[0-9]{3}-[0-9]{4}(?![0-9])|[0-9]{3}-[0-9]{3}-[0-9]{4}(?![0-9]))",
        r"(?:[0-9()/ –-]*[0-9])?(?![\p{L}0-9]|[.,:][0-9])",
    ))
});
static PHONE_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)(?:tel|telefon|telephone|phone|fon|fax|mobil|mobile|handy|ruf|cell|call)\w*[.:]*\s*$")
});
static DATE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^[0-9]{1,2}[/ –-][0-9]{1,2}[/ –-](?:[0-9]{2}|[0-9]{4})$"));
static SCHEME: LazyLock<Regex> = LazyLock::new(|| pattern("(?i)^https?://"));
/// The zero one dials within the country only, as in +49 (0) 761.
static TRUNK_ZERO: LazyLock<Regex> = LazyLock::new(|| pattern(r"^(\+.*?)\(0\)"));

/// What ends a sentence or a bracket around an address, not the address.
const TRAILING: [char; 17] = ['.', ',', ';', ':', '!', '?', ')', ']', '}', '>', '\'', '"', '’', '“', '”', '»', '«'];

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

/// A pattern that gives up on a text too tangled for it finds nothing there.
fn is_in(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

/// The parser is the judge of what was read, as nothing but a page may be opened.
fn page_of(found: &str) -> Option<String> {
    let text = found.trim_end_matches(TRAILING);
    let address = if is_in(&SCHEME, text) { text.to_owned() } else { format!("https://{text}") };
    Url::parse(&address).ok().map(String::from)
}

/// What to dial for `found`; `None` when it is some other number, such as that of a receipt.
fn number_of(found: &str, before: &str) -> Option<String> {
    let digits: String =
        TRUNK_ZERO.replace(found, "$1").chars().filter(|letter| letter.is_ascii_digit() || *letter == '+').collect();
    let count = digits.chars().filter(char::is_ascii_digit).count();
    if !(6..=15).contains(&count) || is_in(&DATE, found) {
        return None;
    }
    // A bare row of digits is a number of anything, unless it says that it is dialled.
    let is_written =
        found.starts_with('+') || (found.contains(['(', ')', '/', ' ', '–', '-']) && !found.starts_with("00"));
    (is_written || is_in(&PHONE_LABEL, before)).then_some(digits)
}

/// What a pattern found in a line may be.
enum Meaning {
    /// Nothing, so other patterns may look at it.
    None,
    /// Something else that no link may be a part of.
    Other,
    Link(String),
}

/// The links in the `words` of a line, in their order.
pub(super) fn links_in(words: &[&str]) -> Vec<TextLink> {
    let mut starts = Vec::new();
    let mut text = String::new();
    for word in words {
        starts.push(text.len());
        text += word;
        text.push(' ');
    }
    let mut taken: Vec<Range<usize>> = Vec::new();
    let mut links = Vec::new();
    let mut look = |pattern: &Regex, meaning_of: fn(&str, &str) -> Meaning| {
        let all = |captures: Captures<'_>| captures.get(0).map(|found| (found.start(), found.as_str().to_owned()));
        for (start, found) in pattern.captures_iter(&text).map_while(Result::ok).filter_map(all) {
            let end = start + found.trim_end().len();
            let first = starts.partition_point(|at| *at <= start).saturating_sub(1);
            let range = first..starts.partition_point(|at| *at < end);
            if taken.iter().any(|other| range.start < other.end && other.start < range.end) {
                continue;
            }
            let address = match meaning_of(&found, &text[..start]) {
                Meaning::None => continue,
                Meaning::Other => None,
                Meaning::Link(address) => Some(address),
            };
            taken.push(range.clone());
            links.extend(address.map(|address| TextLink { words: range, address }));
        }
    };
    // In an address, a percent sign begins an escape.
    look(&EMAIL, |found, _| Meaning::Link(format!("mailto:{}", found.replace('%', "%25"))));
    look(&PAGE, |found, _| page_of(found).map_or(Meaning::None, Meaning::Link));
    look(&IBAN, |_, _| Meaning::Other);
    look(&PHONE, |found, before| {
        number_of(found, before).map_or(Meaning::None, |number| Meaning::Link(format!("tel:{number}")))
    });
    links.sort_by_key(|link| link.words.start);
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words of each link in `line`, and where it leads.
    fn linked(line: &str) -> Vec<(String, String)> {
        let words: Vec<&str> = line.split(' ').collect();
        links_in(&words).into_iter().map(|link| (words[link.words].join(" "), link.address)).collect()
    }

    fn assert_links(line: &str, text: &str, address: &str) {
        assert_eq!(linked(line), [(text.to_owned(), address.to_owned())], "{line}");
    }

    #[test]
    fn finds_pages() {
        assert_links("Mehr unter www.example.de.", "www.example.de.", "https://www.example.de/");
        assert_links("http://example.com/a?b=1", "http://example.com/a?b=1", "http://example.com/a?b=1");
        assert_links("HTTPS://Example.com", "HTTPS://Example.com", "https://example.com/");
        assert_links("(baeckerei-meier.de/brot)", "(baeckerei-meier.de/brot)", "https://baeckerei-meier.de/brot");
        assert_links("WWW.BÄCKER.DE", "WWW.BÄCKER.DE", "https://www.xn--bcker-gra.de/");
    }

    #[test]
    fn opens_nothing_but_pages() {
        for line in [
            "Ende.Danach geht es weiter",
            "z.B. am 1.2.2024",
            "https://",
            "https://).",
            "javascript:alert(1)",
            "intent://scan/#Intent;end",
            "file:///etc/passwd",
            "smb://server/share",
            "bericht.pdf",
        ] {
            assert_eq!(linked(line), [], "{line}");
        }
    }

    #[test]
    fn an_address_for_email_is_one_and_no_page() {
        assert_links("E-Mail: info@example.de, sonst nichts", "info@example.de,", "mailto:info@example.de");
        assert_links("a%0Ab@example.de", "a%0Ab@example.de", "mailto:a%250Ab@example.de");
    }

    #[test]
    fn dials_phone_numbers() {
        assert_links("Tel. 0761 / 123 45 - 0", "0761 / 123 45 - 0", "tel:0761123450");
        assert_links("+49 (0) 761 12345", "+49 (0) 761 12345", "tel:+4976112345");
        assert_links("(0761) 12345", "(0761) 12345", "tel:076112345");
        assert_links("Tel: 076112345", "076112345", "tel:076112345");
        assert_links("Call (555) 123-4567 now", "(555) 123-4567", "tel:5551234567");
        assert_links("555-123-4567", "555-123-4567", "tel:5551234567");
        assert_links("Tel. 0043 1 234567", "0043 1 234567", "tel:00431234567");
    }

    #[test]
    fn dials_no_other_number() {
        for line in [
            "Datum 01.02.2024 07:30",
            "01/02/2024",
            "08-12-24",
            "0,99 EUR",
            "Bon 00123456789",
            "Bon 0012 3456 789",
            "Artikel 0761123456",
            "IBAN DE02 1203 0000 0000 2020 51",
            "IBAN DE02120300000000202051",
            "+49",
            "USt-ID DE0123456789",
        ] {
            assert_eq!(linked(line), [], "{line}");
        }
    }

    #[test]
    fn finds_several_in_the_order_of_the_line() {
        let addresses: Vec<String> =
            linked("+49 761 12345 info@example.de example.de").into_iter().map(|(_, address)| address).collect();
        assert_eq!(addresses, ["tel:+4976112345", "mailto:info@example.de", "https://example.de/"]);
    }

    #[test]
    fn takes_whatever_was_read() {
        assert_eq!(links_in(&[]), []);
        assert_eq!(links_in(&["", ""]), []);
        let tangled = "a-".repeat(5000);
        assert_eq!(links_in(&[&tangled, "–", "👍🏽"]), []);
        assert_links("👍🏽 é example.de", "example.de", "https://example.de/");
    }
}
