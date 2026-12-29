//! The photos of the same subject taken around one, for choosing the best of them: those of the same library and the
//! same contributor on a chain of times without a long gap, as far as they look alike or were taken at nearly the same
//! moment, and those of its stack.
//!
//! The limits come from the times and perceptual hashes of a household's library. Of two of its photos picked at
//! random, 0.4 % differ by fewer than 20 bits, but so do only two thirds of those taken within 5 seconds, which nearly
//! always show the same.

use std::collections::HashMap;

use elea_media::PerceptualHash;
use elea_protocol::{TimelineAsset, TimelineScope, TimelineView};
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row};
use time::Duration;
use uuid::Uuid;

use super::sight::{Libraries, join_seen_by};
use super::timeline::{Bounds, Filter, PLACED, eligible, matching};
use super::{duplicates, uuid};

/// The most photos in the answer, with the one asked about.
const MOST: usize = 12;
/// The longest time from one photo to the next for the chain to go on.
const GAP: Duration = Duration::seconds(30);
/// So close to the photo asked about, another one counts whatever it looks like.
const SAME_MOMENT: Duration = Duration::seconds(3);
/// The most bits in which the perceptual hashes of two photos of the same subject differ.
const ALIKE: u32 = 20;
/// The most assets looked at in either direction. A chain goes on for hours in the photos of a timelapse.
const LOOKED_AT: u16 = 500;

/// A photo as it is compared with others.
struct Candidate {
    id: Uuid,
    /// The local time; `None` when it is not known.
    taken: Option<Duration>,
    phash: Option<PerceptualHash>,
    stack: Option<String>,
}

/// The columns [`Candidate::read`] reads, for asset `a`.
const COLUMNS: &str = "a.id, a.captured_local, a.captured_nanos, a.phash, a.stack_id";

impl Candidate {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let nanos = row.get::<_, Option<i32>>(2)?.unwrap_or(0);
        Ok(Self {
            id: uuid(row, 0)?,
            taken: row.get::<_, Option<i64>>(1)?.map(|local| Duration::new(local, nanos)),
            phash: row.get::<_, Option<i64>>(3)?.map(duplicates::phash_of),
            stack: row.get(4)?,
        })
    }

    fn from(&self, other: &Self) -> Option<Duration> {
        Some((self.taken? - other.taken?).abs())
    }

    fn shows_the_same(&self, other: &Self) -> bool {
        self.from(other).is_some_and(|time| time <= SAME_MOMENT)
            || self.phash.zip(other.phash).is_some_and(|(own, theirs)| own.distance(theirs) <= ALIKE)
    }
}

/// The photo and those near it, in the order they were taken, at most [`MOST`] and the nearest in time first to count;
/// `None` when `user` does not see it or it is in the trash. Of an archived photo they are the archived ones, of any
/// other the others, as the timeline shows them. A video has none.
pub fn nearby(conn: &Connection, user: Uuid, photo: Uuid) -> rusqlite::Result<Option<Vec<TimelineAsset>>> {
    let sql = format!(
        "SELECT {COLUMNS}, a.library_id, a.archived, a.kind = 'image' FROM assets a {seen} \
         WHERE a.id = ?1 AND a.primary_resource_id IS NOT NULL AND a.trashed_at IS NULL",
        seen = join_seen_by!("a", "?2"),
    );
    let asked = conn
        .query_row(&sql, (photo.to_string(), user.to_string()), |row| {
            Ok((Candidate::read(row)?, uuid(row, 5)?, row.get(6)?, row.get(7)?))
        })
        .optional()?;
    let Some((asked, library, archived, is_photo)) = asked else {
        return Ok(None);
    };
    // The library alone: a personal photo that is in the shared one as well belongs to its series all the same.
    let personal = Libraries::of(conn, user, TimelineScope::Personal)?;
    let libraries =
        if personal.ids().contains(&library) { personal } else { Libraries::of(conn, user, TimelineScope::Shared)? };
    let view = if archived { TimelineView::Archive } else { TimelineView::Library };
    let filter = Filter::view(view, None, None, None);

    let mut found = Vec::new();
    if is_photo {
        found = stacked(conn, libraries, &filter, &asked)?;
        for direction in [Direction::Back, Direction::Forward] {
            found.extend(chained(conn, libraries, &filter, &asked, direction)?);
        }
    }
    found.sort_by_key(|near| (near.from(&asked).is_none(), near.from(&asked), near.id));
    found.truncate(MOST - 1);
    found.push(asked);
    found.sort_by_key(|near| (near.taken.is_none(), near.taken, near.id));

    let ids: Vec<Uuid> = found.iter().map(|near| near.id).collect();
    let mut assets: HashMap<Uuid, TimelineAsset> = matching(conn, libraries, &filter, Bounds::default(), &ids)?
        .into_iter()
        .map(|asset| (asset.id, asset))
        .collect();
    Ok(Some(ids.iter().filter_map(|id| assets.remove(id)).collect()))
}

/// The other photos of the stack of `asked`.
fn stacked(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    asked: &Candidate,
) -> rusqlite::Result<Vec<Candidate>> {
    let Some(stack) = &asked.stack else {
        return Ok(Vec::new());
    };
    let sql = format!(
        "SELECT {COLUMNS} FROM assets a WHERE a.stack_id = :stack AND a.id <> :asked AND a.kind = 'image' AND {eligible}",
        eligible = eligible("+a", filter),
    );
    let mut params = filter.params(libraries)?;
    params.extend([(":stack", Value::from(stack.clone())), (":asked", asked.id.to_string().into())]);
    conn.prepare(&sql)?.query_map(&*params, Candidate::read)?.collect()
}

#[derive(Debug, Clone, Copy)]
enum Direction {
    Back,
    Forward,
}

/// Lists the assets of the library of `:asked` from its time on as the index has them, and of each whether it is a
/// photo the chain may go over. That is a column and not a condition, as SQLite would else go through all of a library
/// that others filled before it gives the next one. The plus takes the type from the time, with which the index would
/// not be used for it.
fn chain_sql(filter: &Filter, direction: Direction) -> String {
    let (beyond, order) = match direction {
        Direction::Back => ("<=", "DESC"),
        Direction::Forward => (">=", "ASC"),
    };
    format!(
        "SELECT {COLUMNS}, {PLACED}, a.captured_local IS NOT NULL AND a.kind = 'image' AND a.id <> :asked \
           AND (a.contributor_id, a.guest_name) IS (SELECT contributor_id, guest_name FROM assets WHERE id = :asked) \
           AND {eligible} \
         FROM assets a WHERE a.library_id = (SELECT library_id FROM assets WHERE id = :asked) \
           AND {PLACED} {beyond} (SELECT +captured_local FROM assets WHERE id = :asked) \
         ORDER BY {PLACED} {order} LIMIT {LOOKED_AT}",
        eligible = eligible("+a", filter),
    )
}

/// The photos on the chain from `asked` in one direction that show the same, without those of its stack.
fn chained(
    conn: &Connection,
    libraries: Libraries,
    filter: &Filter,
    asked: &Candidate,
    direction: Direction,
) -> rusqlite::Result<Vec<Candidate>> {
    let Some(start) = asked.taken else {
        return Ok(Vec::new());
    };
    let mut params = filter.params(libraries)?;
    params.push((":asked", asked.id.to_string().into()));
    let mut statement = conn.prepare(&chain_sql(filter, direction))?;
    let mut rows = statement.query(&*params)?;

    let counts = |near: &Candidate| (asked.stack.is_none() || near.stack != asked.stack) && near.shows_the_same(asked);
    // The index knows whole seconds, so what was taken within one comes in any order and is read in full.
    let mut read = Vec::new();
    let mut found = 0;
    let mut last = start.whole_seconds();
    while let Some(row) = rows.next()? {
        let second: i64 = row.get(5)?;
        let enough = found >= MOST - 1 && second != last;
        if enough || (second - last).abs() > GAP.whole_seconds() + 1 {
            break;
        }
        if !row.get::<_, bool>(6)? {
            continue;
        }
        let near = Candidate::read(row)?;
        let Some(taken) = near.taken else { continue };
        let is_beyond = match direction {
            Direction::Back => (taken, near.id) < (start, asked.id),
            Direction::Forward => (taken, near.id) > (start, asked.id),
        };
        if is_beyond {
            last = second;
            found += usize::from(counts(&near));
            read.push((taken, near));
        }
    }
    read.sort_by_key(|(taken, near)| ((*taken - start).abs(), near.id));

    let mut last = start;
    let on_the_chain = read.into_iter().take_while(|&(taken, _)| {
        let goes_on = (taken - last).abs() <= GAP;
        last = taken;
        goes_on
    });
    Ok(on_the_chain.map(|(_, near)| near).filter(counts).collect())
}

#[cfg(test)]
mod tests {
    use elea_protocol::TimelineView;

    use super::{Direction, Filter, chain_sql};
    use crate::testing::TestApp;

    #[tokio::test]
    async fn walks_the_index_of_the_timeline_from_the_photo_on() {
        let filter = Filter::view(TimelineView::Library, None, None, None);
        for (direction, beyond) in [(Direction::Back, '<'), (Direction::Forward, '>')] {
            let plan = TestApp::new().query_plan(chain_sql(&filter, direction)).await;

            let walk = format!("SEARCH a USING INDEX assets_timeline (library_id=? AND <expr>{beyond}?)");
            assert!(plan.contains(&walk), "{plan:#?}");
            // Sorted, they would all be read before the first is given.
            assert!(!plan.iter().any(|step| step.contains("ORDER BY")), "{plan:#?}");
        }
    }
}
