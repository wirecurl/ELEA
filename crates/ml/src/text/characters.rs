//! What the recogniser says about a line, as text.
//!
//! It answers for every eight pixels along the line with how likely each character is there, the first class being
//! none and the last a space. A character is there as often as it is wide, so equal neighbours are one.

use std::path::Path;

use elea_ml_protocol::Failure;

use crate::models::Failed;
use crate::photo::cells;

/// How far a character reaches to each side of where the recogniser sees it, in steps.
const REACH: f32 = 1.5;

/// The characters the recogniser tells apart, in the order of its classes.
pub struct Characters(Vec<char>);

impl Characters {
    /// Reads the `character_dict` of the configuration `PaddleOCR` publishes beside the model. It is YAML, but of one
    /// narrow form: the last entry of the file, one character per line, plain or in single quotes.
    pub fn load(path: &Path) -> Result<Self, Failed> {
        let damaged = |message: &dyn std::fmt::Display| {
            Failed::new(Failure::ModelDamaged, format!("{}: {message}", path.display()))
        };
        let configuration = std::fs::read_to_string(path).map_err(|error| damaged(&error))?;
        let characters = configuration
            .split('\n')
            .skip_while(|line| *line != "  character_dict:")
            .skip(1)
            .filter(|line| !line.is_empty())
            .map(|line| character(line).ok_or_else(|| damaged(&format!("{line:?} is not a character"))))
            .collect::<Result<Vec<_>, _>>()?;
        if characters.is_empty() { Err(damaged(&"no characters")) } else { Ok(Self(characters)) }
    }

    /// How many classes the recogniser tells apart: the characters, none and a space.
    pub fn classes(&self) -> usize {
        self.0.len() + 2
    }

    /// The text in the answer for a line, which holds the likelihood of each class for each step.
    pub fn read(&self, answer: &[f32]) -> Reading {
        let steps = answer.chunks_exact(self.classes());
        let length = cells(steps.len());
        let (mut words, mut sure, mut count) = (Vec::<Word>::new(), 0.0, 0);
        let (mut last, mut apart) = (0, true);
        for (step, likelihoods) in steps.enumerate() {
            let (class, likelihood) =
                likelihoods.iter().copied().enumerate().fold((0, 0.0), |best, (class, likelihood)| {
                    if likelihood > best.1 { (class, likelihood) } else { best }
                });
            let again = class == last;
            last = class;
            if class == 0 || again {
                continue;
            }
            sure += likelihood;
            count += 1;
            let Some(&character) = self.0.get(class - 1).filter(|character| !character.is_whitespace()) else {
                apart = true;
                continue;
            };
            let step = cells(step) + 0.5;
            match words.last_mut() {
                Some(word) if !apart => {
                    word.text.push(character);
                    word.last = step;
                }
                _ => words.push(Word { text: character.to_string(), first: step, last: step }),
            }
            apart = false;
        }
        let mut spans: Vec<[f32; 2]> = words
            .iter()
            .map(|word| [(word.first - REACH).max(0.0) / length, (word.last + REACH).min(length) / length])
            .collect();
        for index in 1..spans.len() {
            let (before, after) = (spans[index - 1][1], spans[index][0]);
            if before > after {
                let middle = f32::midpoint(before, after);
                (spans[index - 1][1], spans[index][0]) = (middle, middle);
            }
        }
        let text = words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
        Reading { text, confidence: if count == 0 { 0.0 } else { sure / cells(count) }, words: spans }
    }
}

struct Word {
    text: String,
    first: f32,
    last: f32,
}

/// The text of a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub text: String,
    /// The mean likelihood of its characters.
    pub confidence: f32,
    /// Where each word begins and ends, as fractions of the line's length.
    pub words: Vec<[f32; 2]>,
}

fn character(line: &str) -> Option<char> {
    let entry = line.strip_prefix("  - ")?;
    let entry = match entry.strip_prefix('\'').and_then(|entry| entry.strip_suffix('\'')) {
        Some("''") => "'",
        Some(quoted) => quoted,
        None => entry,
    };
    let mut characters = entry.chars();
    characters.next().filter(|_| characters.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn characters(configuration: &str) -> Result<Characters, Failed> {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("inference.yml");
        std::fs::write(&path, configuration).expect("written");
        Characters::load(&path)
    }

    /// The answer in which `classes` follow each other, each with the likelihood beside it.
    fn answer(classes: &[(usize, f32)], count: usize) -> Vec<f32> {
        let mut answer = vec![0.0; classes.len() * count];
        for (step, &(class, likelihood)) in classes.iter().enumerate() {
            answer[step * count + class] = likelihood;
        }
        answer
    }

    #[test]
    fn reads_the_characters_of_the_published_configuration() {
        let read = characters(
            "Global:\n  model_name: x\nPostProcess:\n  name: CTCLabelDecode\n  character_dict:\n  - '!'\n  - ''''\n  \
             - '\"'\n  - \\\n  - '0'\n  - ß\n  - \u{3000}\n",
        )
        .expect("characters");

        assert_eq!(read.0, ['!', '\'', '"', '\\', '0', 'ß', '\u{3000}']);
        assert_eq!(read.classes(), 9);
    }

    #[test]
    fn a_configuration_of_another_form_is_damaged() {
        for wrong in [
            "",
            "PostProcess:\n  name: x\n",
            "  character_dict:\n",
            "  character_dict:\n  - ab\n",
            "  character_dict:\n  - ''\n",
            "  character_dict:\n  - a\nOther: 1\n",
        ] {
            assert_eq!(characters(wrong).map(|_| ()).map_err(|e| e.failure), Err(Failure::ModelDamaged), "{wrong:?}");
        }
        let gone = Characters::load(Path::new("/gone/inference.yml")).map(|_| ()).map_err(|error| error.failure);
        assert_eq!(gone, Err(Failure::ModelDamaged));
    }

    #[test]
    fn neighbours_are_one_character_and_a_gap_makes_two() {
        let characters = Characters(vec!['a', 'b', '\u{3000}']);
        let all = [(1, 0.9), (1, 0.7), (0, 1.0), (1, 0.8), (4, 0.6), (4, 0.6), (2, 1.0), (3, 0.5), (0, 1.0), (2, 0.5)];

        let reading = characters.read(&answer(&all, 5));

        assert_eq!(reading.text, "aa b b", "both spaces part words");
        assert!((reading.confidence - (0.9 + 0.8 + 0.6 + 1.0 + 0.5 + 0.5) / 6.0).abs() < 1e-6, "{reading:?}");
        let expected = [[0.0, 0.5], [0.5, 0.8], [0.8, 1.0]];
        assert_eq!(reading.words.len(), expected.len());
        for (word, expected) in reading.words.iter().zip(expected) {
            assert!(word.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6), "{:?}", reading.words);
        }
    }

    #[test]
    fn a_line_without_characters_is_empty() {
        let characters = Characters(vec!['a']);
        let nothing = Reading { text: String::new(), confidence: 0.0, words: Vec::new() };

        assert_eq!(characters.read(&[]), nothing);
        assert_eq!(characters.read(&answer(&[(0, 1.0), (0, 1.0)], 3)), nothing);
        assert_eq!(characters.read(&[f32::NAN; 6]), nothing);
    }
}
