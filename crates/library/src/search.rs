//! What photos are searched for: words, which the server looks for, and filters, which the store applies as well.

use elea_protocol::{Collection, KeywordsMatch};
use serde::{Deserialize, Serialize};

use crate::store::keyword_key;

/// What photos are searched for. Without a text it finds whatever passes the filters, the newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PhotoSearch {
    pub text: String,
    pub filters: SearchFilters,
}

/// Narrows a search. As text it tells the results of a search from those of others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchFilters {
    /// Only what belongs to it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<Collection>,
    /// At least so many stars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rating: Option<u8>,
    /// No stars, which leaves `rating` out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unrated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    pub keywords_match: KeywordsMatch,
}

impl Default for SearchFilters {
    fn default() -> Self {
        Self {
            collection: None,
            rating: None,
            unrated: false,
            keywords: Vec::new(),
            keywords_match: KeywordsMatch::All,
        }
    }
}

impl SearchFilters {
    fn is_set(&self) -> bool {
        self.collection.is_some() || self.has_labels()
    }

    /// Whether they ask for stars or keywords, or for none.
    pub(crate) fn has_labels(&self) -> bool {
        self.rating.is_some() || self.unrated || !self.keywords.is_empty()
    }

    /// The keys of the keywords as a JSON list, the `:keywords` of [`Self::labels`].
    pub(crate) fn keyword_keys(&self) -> Option<String> {
        let keys = self.keywords.iter().map(|name| keyword_key(name));
        (!self.keywords.is_empty()).then(|| serde_json::Value::from_iter(keys).to_string())
    }

    /// The condition on the stars and keywords of an asset `x`, each part of which begins with AND.
    pub(crate) fn labels(&self, x: &str) -> String {
        let stars = match self.rating {
            Some(stars) => format!(" AND {x}.rating >= {stars}"),
            None if self.unrated => format!(" AND {x}.rating IS NULL"),
            None => String::new(),
        };
        if self.keywords.is_empty() {
            return stars;
        }
        let has = format!("EXISTS (SELECT 1 FROM json_each({x}.keywords) k WHERE keyword_key(k.value) = w.value)");
        let wanted = "SELECT 1 FROM json_each(:keywords) w WHERE";
        let keywords = match self.keywords_match {
            KeywordsMatch::All => format!("NOT EXISTS ({wanted} NOT {has})"),
            KeywordsMatch::Any => format!("EXISTS ({wanted} {has})"),
        };
        format!("{stars} AND {x}.keywords != '[]' AND {keywords}")
    }
}

impl PhotoSearch {
    /// Tells its results apart from those of others.
    #[must_use]
    pub fn id(&self) -> String {
        match serde_json::to_string(&self.filters) {
            // Nobody types a line break into a search, and JSON escapes it.
            Ok(filters) if self.filters.is_set() => format!("{filters}\n{}", self.text),
            _ => self.text.clone(),
        }
    }

    /// The search with this [`PhotoSearch::id`].
    #[must_use]
    pub fn with_id(id: &str) -> Self {
        let narrowed =
            id.split_once('\n').and_then(|(filters, text)| Some((serde_json::from_str(filters).ok()?, text)));
        match narrowed {
            Some((filters, text)) => Self { text: text.to_owned(), filters },
            None => Self { text: id.to_owned(), filters: SearchFilters::default() },
        }
    }

    /// The filters of a search without a text, which the store answers.
    pub(crate) fn filters_alone(id: &str) -> Option<SearchFilters> {
        let search = Self::with_id(id);
        (search.text.is_empty() && search.filters.is_set()).then_some(search.filters)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_reads_as_it_was_written() {
        let plain = PhotoSearch { text: "beach".to_owned(), ..PhotoSearch::default() };
        assert_eq!(plain.id(), "beach");
        let filters = [
            SearchFilters { collection: Some(Collection::Selfies), ..SearchFilters::default() },
            SearchFilters { rating: Some(3), ..SearchFilters::default() },
            SearchFilters { unrated: true, ..SearchFilters::default() },
            SearchFilters {
                keywords: vec!["Zoo".to_owned(), "a\nb \"c\"".to_owned()],
                keywords_match: KeywordsMatch::Any,
                ..SearchFilters::default()
            },
        ];
        for text in ["", "beach", "{\"rating\":3}"] {
            for filters in filters.clone() {
                let search = PhotoSearch { text: text.to_owned(), filters };
                assert_eq!(PhotoSearch::with_id(&search.id()), search);
                assert_eq!(PhotoSearch::filters_alone(&search.id()).is_some(), text.is_empty());
            }
        }
    }

    #[test]
    fn what_holds_no_filters_is_a_text() {
        for id in ["", "beach", "pets\nbeach", "{\"collection\":\"pets\"}\nbeach", "{\"rating\":3}"] {
            assert_eq!(PhotoSearch::with_id(id), PhotoSearch { text: id.to_owned(), ..PhotoSearch::default() });
            assert_eq!(PhotoSearch::filters_alone(id), None);
        }
    }
}
