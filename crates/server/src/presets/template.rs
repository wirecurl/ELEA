//! Presets of Lightroom before version 7.3: a Lua table in a `.lrtemplate` file. Only literals are read; nothing runs.

use elea_protocol::PresetFailureReason;

use super::camera_raw::Settings;
use super::{Origin, title};

/// The deepest table within tables.
const MAX_DEPTH: usize = 16;

#[derive(Debug, PartialEq)]
enum Value {
    /// Text, a number or `true` and `false`, as written.
    Plain(String),
    Table(Vec<(Option<String>, Value)>),
}

/// The settings of a develop preset, and what it calls itself.
pub fn read(text: &str) -> Result<(Settings, Origin), PresetFailureReason> {
    let mut reader = Reader { rest: text.trim_start_matches('\u{feff}') };
    reader.word().and_then(|_| reader.sign('=')).ok_or(PresetFailureReason::NotAPreset)?;
    let template = reader.value(0).ok_or(PresetFailureReason::Damaged)?;
    let settings = entry(&template, "value").and_then(|value| entry(value, "settings"));
    let (Some("Develop"), Some(Value::Table(entries))) = (text_of(&template, "type"), settings) else {
        return Err(PresetFailureReason::NotAPreset);
    };
    let mut settings = Settings::default();
    for (name, value) in entries {
        let Some(name) = name.clone() else { continue };
        match value {
            Value::Plain(value) => {
                settings.values.insert(name, value.clone());
            }
            Value::Table(items) if items.is_empty() => {}
            Value::Table(items) => {
                let plain = items.iter().map(|(name, item)| match (name, item) {
                    (None, Value::Plain(item)) => Some(item.clone()),
                    _ => None,
                });
                if let Some(list) = plain.collect() {
                    settings.lists.insert(name, list);
                } else {
                    settings.structures.insert(name);
                }
            }
        }
    }
    let name = text_of(&template, "title").or_else(|| text_of(&template, "internalName")).and_then(title);
    Ok((settings, Origin { name, group: None }))
}

fn entry<'a>(table: &'a Value, name: &str) -> Option<&'a Value> {
    let Value::Table(entries) = table else { return None };
    entries.iter().find(|(key, _)| key.as_deref() == Some(name)).map(|(_, value)| value)
}

fn text_of<'a>(table: &'a Value, name: &str) -> Option<&'a str> {
    match entry(table, name)? {
        Value::Plain(text) => Some(text),
        Value::Table(_) => None,
    }
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn skip(&mut self) {
        loop {
            self.rest = self.rest.trim_start();
            let Some(comment) = self.rest.strip_prefix("--") else { return };
            self.rest = comment.split_once('\n').map_or("", |(_, rest)| rest);
        }
    }

    fn sign(&mut self, sign: char) -> Option<()> {
        self.skip();
        self.rest = self.rest.strip_prefix(sign)?;
        Some(())
    }

    fn word(&mut self) -> Option<String> {
        self.skip();
        let end = self.rest.find(|char: char| !char.is_ascii_alphanumeric() && char != '_').unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        (!word.is_empty() && !word.starts_with(|first: char| first.is_ascii_digit())).then(|| word.to_owned())
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        self.skip();
        match self.rest.chars().next()? {
            '{' if depth < MAX_DEPTH => self.table(depth),
            '"' | '\'' => self.text().map(Value::Plain),
            '-' | '.' | '0'..='9' => {
                let number = |char: char| char.is_ascii_digit() || matches!(char, '-' | '+' | '.' | 'e' | 'E');
                let end = self.rest.find(|char| !number(char)).unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                Some(Value::Plain(number.to_owned()))
            }
            _ => self.word().filter(|word| word == "true" || word == "false").map(Value::Plain),
        }
    }

    fn table(&mut self, depth: usize) -> Option<Value> {
        self.sign('{')?;
        let mut entries = Vec::new();
        while self.sign('}').is_none() {
            let start = self.rest;
            let key = if self.sign('[').is_some() {
                let key = self.text()?;
                self.sign(']')?;
                Some(key)
            } else {
                self.word()
            };
            // A word without `=` is a value.
            let key = key.filter(|_| self.sign('=').is_some());
            if key.is_none() {
                self.rest = start;
            }
            entries.push((key, self.value(depth + 1)?));
            if self.sign(',').is_none() && self.sign(';').is_none() {
                self.sign('}')?;
                break;
            }
        }
        Some(Value::Table(entries))
    }

    fn text(&mut self) -> Option<String> {
        self.skip();
        let mut chars = self.rest.char_indices();
        let (_, quote) = chars.next().filter(|(_, quote)| matches!(quote, '"' | '\''))?;
        let mut text = String::new();
        while let Some((index, char)) = chars.next() {
            match char {
                '\\' => match chars.next()?.1 {
                    'n' => text.push('\n'),
                    't' => text.push('\t'),
                    'r' => text.push('\r'),
                    // Bytes by number are nothing that matters in a name.
                    digit if digit.is_ascii_digit() => text.push('\u{fffd}'),
                    other => text.push(other),
                },
                char if char == quote => {
                    self.rest = &self.rest[index + 1..];
                    return Some(text);
                }
                char => text.push(char),
            }
        }
        None
    }
}
