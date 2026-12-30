//! The user's notices: what other members put in the trash of what the user contributed to the shared library, and what
//! needs the user's attention, such as a full disk or a phone that stopped backing up.
//!
//! They are account data the server keeps apart from the sync, so the library holds them in memory and fetches them
//! again with every refresh, which every change event of the server starts. Offline there are none to show.

use std::collections::HashSet;

use elea_protocol::{AlbumMemberRole, AlbumNotice, NoticePage, SpaceLevel, TrashNotice};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{Client, Result};
use crate::model::{AlbumRole, Alert, AlertSubject, Disk, GuestNotice, SharedAlbum, Shortage};

/// Notices per request; most users have a handful.
const PAGE: u32 = 100;

/// A notice as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notice {
    pub id: Uuid,
    /// The names of who put the assets in the trash, the latest first.
    pub trashed_by: Vec<String>,
    /// Seconds since 1970.
    pub updated_at: i64,
    pub seen: bool,
    pub count: u32,
    pub deleted: u32,
    /// Those still in the trash.
    pub asset_ids: Vec<String>,
    /// The latest few of them.
    pub previews: Vec<String>,
}

impl From<TrashNotice> for Notice {
    fn from(notice: TrashNotice) -> Self {
        Self {
            id: notice.id,
            trashed_by: notice.trashed_by.into_iter().map(|member| member.name).collect(),
            updated_at: notice.updated_at.unix_timestamp(),
            seen: notice.seen_at.is_some(),
            count: notice.count,
            deleted: notice.deleted,
            asset_ids: notice.asset_ids.iter().map(Uuid::to_string).collect(),
            previews: notice.previews.iter().map(|asset| asset.id.to_string()).collect(),
        }
    }
}

impl From<elea_protocol::Alert> for Alert {
    fn from(alert: elea_protocol::Alert) -> Self {
        Self {
            id: alert.id.to_string(),
            created_at: alert.created_at.unix_timestamp(),
            seen: alert.seen_at.is_some(),
            about: alert.about.into(),
        }
    }
}

impl From<elea_protocol::AlertSubject> for AlertSubject {
    fn from(about: elea_protocol::AlertSubject) -> Self {
        use elea_protocol::AlertSubject as Subject;
        match about {
            Subject::Space { away: true, .. } => Self::OriginalsAway,
            Subject::Space { level, originals, database, away: false } => Self::Space {
                shortage: match level {
                    // The server sends none about a disk with enough.
                    SpaceLevel::Enough | SpaceLevel::Low => Shortage::Low,
                    SpaceLevel::DerivedWaits => Shortage::DerivedWaits,
                    SpaceLevel::Full => Shortage::Full,
                },
                disk: if originals {
                    Disk::Originals
                } else if database {
                    Disk::Database
                } else {
                    Disk::Previews
                },
            },
            Subject::SnapshotFailed => Self::SnapshotFailed,
            Subject::SnapshotOverdue => Self::SnapshotOverdue,
            Subject::Damage { originals } => Self::Damage { originals },
            Subject::SilentDevice { device_id, name, last_seen_at, .. } => Self::SilentDevice {
                device_id: device_id.to_string(),
                name,
                last_seen_at: last_seen_at.unix_timestamp(),
            },
        }
    }
}

impl From<AlbumNotice> for SharedAlbum {
    fn from(notice: AlbumNotice) -> Self {
        Self {
            id: notice.id.to_string(),
            album: notice.album_id.to_string(),
            name: notice.name,
            owner: notice.owner.name,
            role: match notice.role {
                AlbumMemberRole::Contributor => AlbumRole::Contributor,
                AlbumMemberRole::Viewer => AlbumRole::Viewer,
            },
            created_at: notice.created_at.unix_timestamp(),
            seen: notice.seen_at.is_some(),
        }
    }
}

impl From<elea_protocol::GuestNotice> for GuestNotice {
    fn from(notice: elea_protocol::GuestNotice) -> Self {
        Self {
            id: notice.id.to_string(),
            count: notice.count,
            guest: notice.guest_name,
            others: notice.others,
            expires_at: notice.expires_at.map(OffsetDateTime::unix_timestamp),
            updated_at: notice.updated_at.unix_timestamp(),
            seen: notice.seen_at.is_some(),
        }
    }
}

/// Every notice and alert of the user, newest first, and whether they are told about trashed assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notices {
    pub alerts: Vec<Alert>,
    pub albums: Vec<SharedAlbum>,
    pub guests: Vec<GuestNotice>,
    pub entries: Vec<Notice>,
    pub trashed: bool,
}

pub(crate) async fn fetch(client: &Client) -> Result<Notices> {
    let ((entries, page), settings) = tokio::try_join!(all(client), client.notice_settings())?;
    Ok(Notices {
        alerts: page.alerts.into_iter().map(Alert::from).collect(),
        albums: page.albums.into_iter().map(SharedAlbum::from).collect(),
        guests: page.guests.into_iter().map(GuestNotice::from).collect(),
        entries,
        trashed: settings.trashed,
    })
}

/// Reads every page, of which each has the rest, so that comes with the last one. A notice that moved up while the pages
/// were read shows once; one the server reorders past the pages read is fetched with the refresh its change starts.
async fn all(client: &Client) -> Result<(Vec<Notice>, NoticePage)> {
    let mut notices: Vec<Notice> = Vec::new();
    let mut ids = HashSet::new();
    let mut offset = 0;
    loop {
        let mut page = client.notices(offset, PAGE).await?;
        // A page without notices ends the list even if the server says more follow.
        let last = !page.has_more || page.notices.is_empty();
        notices.extend(
            std::mem::take(&mut page.notices).into_iter().filter(|notice| ids.insert(notice.id)).map(Notice::from),
        );
        if last {
            return Ok((notices, page));
        }
        offset = offset.saturating_add(PAGE);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

    use super::*;

    fn notice(id: Uuid, seen: bool) -> Value {
        json!({
            "id": id,
            "trashedBy": [{ "id": Uuid::now_v7(), "name": "BEN" }, { "id": Uuid::now_v7(), "name": "CLEO" }],
            "updatedAt": "2026-12-20T10:00:00Z",
            "seenAt": if seen { json!("2026-12-21T08:00:00Z") } else { Value::Null },
            "count": 3,
            "deleted": 1,
            "assetIds": [id],
            "previews": [],
        })
    }

    fn page(notices: &[Value], has_more: bool) -> ResponseTemplate {
        ResponseTemplate::new(200)
            .set_body_json(json!({ "notices": notices, "unseen": 1, "alerts": [], "hasMore": has_more }))
    }

    async fn server() -> (MockServer, Client) {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/me/notice-settings"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "trashed": false })))
            .mount(&server)
            .await;
        let base = elea_immich::parse_server_address(&server.uri()).expect("address");
        let client = Client::new(base, "token").expect("client");
        (server, client)
    }

    fn notices_at(offset: u32) -> MockBuilder {
        Mock::given(method("GET")).and(path("/api/me/notices")).and(query_param("offset", offset.to_string()))
    }

    #[tokio::test]
    async fn reads_every_page_and_shows_a_notice_that_moved_up_once() {
        let (server, client) = server().await;
        let (first, second, third) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let full: Vec<Value> =
            std::iter::once(notice(first, false)).chain((1..PAGE).map(|_| notice(Uuid::now_v7(), true))).collect();
        notices_at(0).respond_with(page(&full, true)).expect(1).mount(&server).await;
        notices_at(PAGE)
            .respond_with(page(&[notice(first, false), notice(second, true), notice(third, true)], false))
            .expect(1)
            .mount(&server)
            .await;

        let fetched = fetch(&client).await.expect("notices");

        assert!(!fetched.trashed);
        let count = usize::try_from(PAGE).expect("small") + 2;
        assert_eq!(fetched.entries.len(), count);
        assert_eq!(fetched.entries.iter().map(|notice| notice.id).collect::<HashSet<_>>().len(), count);
        let first = &fetched.entries[0];
        assert_eq!(first.trashed_by, ["BEN", "CLEO"]);
        assert_eq!((first.count, first.deleted, first.seen), (3, 1, false));
        assert_eq!(first.updated_at, 1_797_760_800);
        assert_eq!(fetched.entries[count - 1].id, third);
        assert!(fetched.entries[count - 1].seen);
    }

    #[tokio::test]
    async fn an_empty_page_ends_the_list_whatever_the_server_says() {
        let (server, client) = server().await;
        notices_at(0).respond_with(page(&[], true)).expect(1).mount(&server).await;

        assert_eq!(fetch(&client).await.expect("notices").entries, Vec::new());
    }

    #[tokio::test]
    async fn reads_what_needs_attention() {
        let (server, client) = server().await;
        let (alert, device) = (Uuid::now_v7(), Uuid::now_v7());
        let subjects = [
            json!({ "type": "space", "level": "derivedWaits", "originals": false }),
            json!({ "type": "space", "level": "full", "originals": false, "database": true }),
            json!({ "type": "space", "level": "low", "originals": true }),
            json!({ "type": "space", "level": "full", "originals": true, "away": true }),
            json!({ "type": "snapshotFailed" }),
            json!({ "type": "snapshotOverdue" }),
            json!({ "type": "damage", "originals": 3 }),
            json!({
                "type": "silentDevice",
                "deviceId": device,
                "name": "Pixel",
                "platform": "android",
                "lastSeenAt": "2026-12-20T10:00:00Z",
            }),
        ];
        let alerts = subjects.map(|about| {
            json!({ "id": alert, "createdAt": "2026-12-21T10:00:00Z", "seenAt": "2026-12-21T10:01:00Z", "about": about })
        });
        let body = json!({ "notices": [], "unseen": 0, "alerts": alerts, "hasMore": false });
        notices_at(0).respond_with(ResponseTemplate::new(200).set_body_json(body)).mount(&server).await;

        let fetched = fetch(&client).await.expect("notices").alerts;

        let of = |about| Alert { id: alert.to_string(), created_at: 1_797_847_200, seen: true, about };
        let space = |shortage, disk| of(AlertSubject::Space { shortage, disk });
        assert_eq!(
            fetched,
            [
                space(Shortage::DerivedWaits, Disk::Previews),
                space(Shortage::Full, Disk::Database),
                space(Shortage::Low, Disk::Originals),
                of(AlertSubject::OriginalsAway),
                of(AlertSubject::SnapshotFailed),
                of(AlertSubject::SnapshotOverdue),
                of(AlertSubject::Damage { originals: 3 }),
                of(AlertSubject::SilentDevice {
                    device_id: device.to_string(),
                    name: "Pixel".to_owned(),
                    last_seen_at: 1_797_760_800,
                }),
            ]
        );
    }

    #[tokio::test]
    async fn a_failed_page_fails_the_whole_fetch() {
        let (server, client) = server().await;
        notices_at(0).respond_with(page(&[notice(Uuid::now_v7(), false)], true)).mount(&server).await;
        notices_at(PAGE).respond_with(ResponseTemplate::new(503)).mount(&server).await;

        let error = fetch(&client).await.expect_err("a failure");
        assert!(error.is_transient());
    }
}
