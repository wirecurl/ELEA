//! Corrections of when and where assets were taken. Elea only. They need the server and are not queued: only there is
//! known what a file says, which place lies at a location and which times are taken.

use elea_immich::Location;
use elea_protocol::{
    AssetSelection, CaptureOffsetChange, CaptureTimeChange, CaptureTimeShift, Command, CommandRequest, CorrectionUndo,
    LocationChange,
};
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use crate::model::{CaptureTimes, Corrected, Correction, FoundPlace, Moment, RulePlace};
use crate::{Error, Library, MAX_COMMAND_ASSETS, Result, elea, elea_id};

impl Library {
    /// What the capture times of some assets have in common, which a correction starts from. Blocks; call it from a
    /// worker thread.
    pub fn capture_times(&self, keys: &[i64]) -> Result<CaptureTimes> {
        let client = self.elea()?;
        let span = self.inner.store.capture_span(keys)?;
        let id = |key: Option<i64>| key.map(|key| self.asset_id(key).and_then(|id| elea_id(&id))).transpose();
        // One alone tells what its file says even when that is no capture time.
        let first = id(span.dated.first().or(keys.first()).copied())?.ok_or(Error::UnknownAsset)?;
        let last = id(span.dated.last().copied())?.unwrap_or(first);
        let fetched = self.inner.runtime.block_on(async {
            if first == last {
                let asset = client.asset(first).await?;
                Ok::<_, elea::Error>((asset.clone(), asset))
            } else {
                tokio::try_join!(client.asset(first), client.asset(last))
            }
        });
        let (first, last) = self.inner.noting(&client, fetched)?;
        let offset = |asset: &elea_protocol::Asset| asset.capture.and_then(|capture| capture.offset_seconds);
        // The store takes an unknown offset for none, which only the server tells apart, and it is asked for two.
        let known = span.dated.len() <= 2 || offset(&first) != Some(0);
        let shared = span.one_offset && known && offset(&first) == offset(&last);
        Ok(CaptureTimes {
            first: first.capture.map(Moment::from),
            last: last.capture.map(Moment::from),
            offset: offset(&first).filter(|_| shared),
            original: match keys {
                [_] => first.capture_correction.map(|correction| correction.original.map(Moment::from)),
                _ => None,
            },
            dated: span.dated,
        })
    }

    /// The places the server knows whose names begin with `name`, the best match first. Blocks; call it from a worker
    /// thread.
    pub fn find_places(&self, name: &str) -> Result<Vec<FoundPlace>> {
        let client = self.elea()?;
        let found = self.inner.runtime.block_on(client.find_places(name.trim()));
        Ok(self.inner.noting(&client, found)?.into_iter().map(FoundPlace::from).collect())
    }

    /// Corrects the assets and returns once the library shows it. Those that are gone or in the trash are left out,
    /// unless all of them are. More than a command takes go in several; when the server refuses a later one, the others
    /// stay and [`Corrected::failed`] says why. Blocks; call it from a worker thread.
    pub fn correct(&self, keys: &[i64], correction: Correction) -> Result<Corrected> {
        self.correct_in_parts(keys, correction, MAX_COMMAND_ASSETS)
    }

    fn correct_in_parts(&self, keys: &[i64], correction: Correction, most: usize) -> Result<Corrected> {
        let ids = self.inner.store.asset_ids(keys)?;
        let ids = ids.iter().map(|id| elea_id(id)).collect::<Result<Vec<_>>>()?;
        if ids.is_empty() {
            return Err(Error::UnknownAsset);
        }
        let command = correction.command()?;
        self.arrange(async |client| {
            let mut corrected = Corrected { commands: Vec::new(), count: 0, left_out: 0, failed: None };
            let mut all_left_out = None;
            for ids in ids.chunks(most) {
                match correct_others(client, &command, ids).await {
                    Ok((id, count)) => {
                        corrected.commands.push(id.to_string());
                        corrected.count += count;
                        corrected.left_out += ids.len() - count;
                    }
                    Err(error) if !error.in_the_way().is_empty() => {
                        corrected.left_out += ids.len();
                        all_left_out = Some(error);
                    }
                    Err(error) if corrected.count == 0 => return Err(error),
                    Err(error) => {
                        corrected.failed = Some(error.into());
                        break;
                    }
                }
            }
            match all_left_out {
                Some(error) if corrected.count == 0 => Err(error),
                _ => Ok(corrected),
            }
        })
    }

    /// Takes corrections back that [`Library::correct`] made, and returns once the library shows it. Blocks; call it
    /// from a worker thread.
    pub fn undo_corrections(&self, commands: &[String]) -> Result<()> {
        let commands = commands
            .iter()
            .map(|id| Uuid::parse_str(id).map_err(|_| Error::UnknownCorrection))
            .collect::<Result<Vec<_>>>()?;
        self.arrange(async |client| {
            let (mut undone, mut nothing_left) = (false, None);
            for command_id in commands {
                match client.command(&request(Command::UndoCorrection(CorrectionUndo { command_id }))).await {
                    Ok(_) => undone = true,
                    // All it corrected is gone, which need not be so for the next.
                    Err(error) if error.code() == Some(elea::code::CORRECTION_NOT_FOUND) => nothing_left = Some(error),
                    Err(error) => return Err(error),
                }
            }
            match nothing_left {
                Some(error) if !undone => Err(error),
                _ => Ok(()),
            }
        })
    }
}

fn request(command: Command) -> CommandRequest {
    CommandRequest { id: Uuid::now_v7(), command }
}

/// Sends what `command` makes of `ids`, without those in the way when there are others. Returns its id and how many it
/// went to.
async fn correct_others(
    client: &elea::Client,
    command: &CommandFor,
    ids: &[Uuid],
) -> std::result::Result<(Uuid, usize), elea::Error> {
    let mut left = ids.to_vec();
    loop {
        let request = request(command(left.clone()));
        let Err(error) = client.command(&request).await else { return Ok((request.id, left.len())) };
        let named = left.len();
        left.retain(|id| !error.in_the_way().contains(id));
        if left.is_empty() || left.len() == named {
            return Err(error);
        }
    }
}

/// Makes the command for some assets.
type CommandFor = dyn Fn(Vec<Uuid>) -> Command;

impl Correction {
    fn command(self) -> Result<Box<CommandFor>> {
        Ok(match self {
            Self::Time(moment) => {
                let (local, offset_seconds) = (moment.clock()?, moment.offset);
                Box::new(move |asset_ids| {
                    Command::SetCaptureTime(CaptureTimeChange { asset_ids, local, offset_seconds })
                })
            }
            Self::Shift(seconds) => {
                Box::new(move |asset_ids| Command::ShiftCaptureTime(CaptureTimeShift { asset_ids, seconds }))
            }
            Self::Offset(offset_seconds) => {
                Box::new(move |asset_ids| Command::SetCaptureOffset(CaptureOffsetChange { asset_ids, offset_seconds }))
            }
            Self::OriginalTime => Box::new(|asset_ids| Command::ResetCaptureTime(AssetSelection { asset_ids })),
            Self::Location(Location { latitude, longitude }) => {
                Box::new(move |asset_ids| Command::SetLocation(LocationChange { asset_ids, latitude, longitude }))
            }
            Self::NoLocation => Box::new(|asset_ids| Command::RemoveLocation(AssetSelection { asset_ids })),
            Self::OriginalLocation => Box::new(|asset_ids| Command::ResetLocation(AssetSelection { asset_ids })),
        })
    }
}

impl Moment {
    fn clock(self) -> Result<PrimitiveDateTime> {
        let clock = OffsetDateTime::from_unix_timestamp(self.local).map_err(|_| Error::InvalidMoment)?;
        let clock = clock.replace_nanosecond(self.nanos).map_err(|_| Error::InvalidMoment)?;
        Ok(PrimitiveDateTime::new(clock.date(), clock.time()))
    }
}

impl From<elea_protocol::Capture> for Moment {
    fn from(capture: elea_protocol::Capture) -> Self {
        Self {
            local: capture.local.assume_utc().unix_timestamp(),
            nanos: capture.local.nanosecond(),
            offset: capture.offset_seconds,
        }
    }
}

impl From<elea_protocol::Place> for FoundPlace {
    fn from(place: elea_protocol::Place) -> Self {
        Self {
            city: place.city,
            region: place.region,
            german: place.de,
            country_code: place.country_code,
            location: Location { latitude: place.latitude, longitude: place.longitude },
        }
    }
}

impl From<elea_protocol::PlaceSummary> for RulePlace {
    fn from(summary: elea_protocol::PlaceSummary) -> Self {
        Self { id: summary.place.id, place: summary.place.into() }
    }
}

#[cfg(test)]
mod tests;
