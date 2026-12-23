//! The user's notices: what other members put in the trash of what the user contributed to the shared library.
//!
//! They are account data the server keeps apart from the sync, so the library holds them in memory and fetches them
//! again with every refresh, which every change event of the server starts. Offline there are none to show.

use std::collections::HashSet;

use elea_protocol::TrashNotice;
use uuid::Uuid;

use super::{Client, Result};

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

/// Every notice of the user, newest first, and whether they are told about trashed assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Notices {
    pub entries: Vec<Notice>,
    pub trashed: bool,
}

pub(crate) async fn fetch(client: &Client) -> Result<Notices> {
    let (notices, settings) = tokio::try_join!(all(client), client.notice_settings())?;
    Ok(Notices { entries: notices, trashed: settings.trashed })
}

/// Reads every page. A notice that moved up while the pages were read shows once; one the server reorders past the
/// pages read is fetched with the refresh its change starts.
async fn all(client: &Client) -> Result<Vec<Notice>> {
    let mut notices: Vec<Notice> = Vec::new();
    let mut ids = HashSet::new();
    let mut offset = 0;
    loop {
        let page = client.notices(offset, PAGE).await?;
        // A page without notices ends the list even if the server says more follow.
        let last = !page.has_more || page.notices.is_empty();
        notices.extend(page.notices.into_iter().filter(|notice| ids.insert(notice.id)).map(Notice::from));
        if last {
            return Ok(notices);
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
    async fn a_failed_page_fails_the_whole_fetch() {
        let (server, client) = server().await;
        notices_at(0).respond_with(page(&[notice(Uuid::now_v7(), false)], true)).mount(&server).await;
        notices_at(PAGE).respond_with(ResponseTemplate::new(503)).mount(&server).await;

        let error = fetch(&client).await.expect_err("a failure");
        assert!(error.is_transient());
    }
}
