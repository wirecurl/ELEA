//! What takes a pass through the library to count, kept to answer the same question again.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, PoisonError};

use jiff::civil::Date;
use rusqlite::Connection;

/// Answers as last counted. They hold until anything in the server changes or the day does, which moves a time up to
/// today, so nobody has to remember to drop them.
#[derive(Debug)]
pub struct Counted<Question, Answer>(Mutex<Kept<Question, Answer>>);

/// The sequence number of the latest change and the day something was counted at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct At(i64, Date);

impl At {
    /// Where the server stands on `today`, in the snapshot that is counted.
    pub fn on(conn: &Connection, today: Date) -> rusqlite::Result<Self> {
        Ok(Self(super::current_seq(conn)?, today))
    }
}

#[derive(Debug)]
struct Kept<Question, Answer> {
    at: At,
    answers: HashMap<Question, Answer>,
}

impl<Question, Answer> Default for Counted<Question, Answer> {
    fn default() -> Self {
        Self(Mutex::new(Kept { at: At(0, Date::default()), answers: HashMap::new() }))
    }
}

impl<Question: Eq + Hash, Answer: Clone> Counted<Question, Answer> {
    /// The answer to `question` on `today`, for which `count` looks when it is not known.
    pub(super) fn get(
        &self,
        conn: &Connection,
        today: Date,
        question: Question,
        count: impl FnOnce() -> rusqlite::Result<Answer>,
    ) -> rusqlite::Result<Answer> {
        let at = At::on(conn, today)?;
        if let Some(known) = self.known(at, &question) {
            return Ok(known);
        }
        let answer = count()?;
        self.keep(at, [(question, answer.clone())]);
        Ok(answer)
    }

    pub(super) fn known(&self, at: At, question: &Question) -> Option<Answer> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        (kept.at == at).then(|| kept.answers.get(question).cloned()).flatten()
    }

    pub(super) fn keep(&self, at: At, answers: impl IntoIterator<Item = (Question, Answer)>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.at != at {
            *kept = Kept { at, answers: HashMap::new() };
        }
        kept.answers.extend(answers);
    }
}
