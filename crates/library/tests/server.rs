//! Changes against a real, throwaway Immich server. Run them with `mise run test:immich`.

mod common;

use std::sync::mpsc::Receiver;

use common::{MemorySecrets, open, paths, wait_for, wait_for_queue};
use elea_immich::{Access, ApiKey, BucketFilter, Client, Visibility};
use elea_library::{Event, Library, Scope};

fn server() -> (String, String) {
    let server = std::env::var("ELEA_TEST_IMMICH_SERVER").expect("ELEA_TEST_IMMICH_SERVER; run mise run test:immich");
    let key = std::env::var("ELEA_TEST_IMMICH_KEY").expect("ELEA_TEST_IMMICH_KEY; run mise run test:immich");
    (server, key)
}

/// Reads the server directly, past the library and its queue.
struct Server {
    runtime: tokio::runtime::Runtime,
    client: Client,
}

impl Server {
    fn new() -> Self {
        let (server, key) = server();
        let base = elea_immich::parse_server_address(&server).expect("address");
        let client = Client::new(base, ApiKey::new(&key).expect("key"), Access::ReadWrite).expect("client");
        Self { runtime: tokio::runtime::Runtime::new().expect("runtime"), client }
    }

    fn ids(&self, filter: &BucketFilter) -> Vec<String> {
        self.runtime.block_on(async {
            let mut ids = Vec::new();
            for bucket in self.client.time_buckets(filter).await.expect("buckets") {
                let month = self.client.time_bucket(filter, bucket.month).await.expect("bucket");
                ids.extend(month.into_iter().map(|asset| asset.id));
            }
            ids
        })
    }

    fn favorites(&self) -> Vec<String> {
        self.ids(&BucketFilter {
            is_favorite: Some(true),
            visibility: Some(Visibility::Timeline),
            ..BucketFilter::default()
        })
    }

    fn archive(&self) -> Vec<String> {
        self.ids(&BucketFilter { visibility: Some(Visibility::Archive), ..BucketFilter::default() })
    }

    fn trash(&self) -> Vec<String> {
        self.ids(&BucketFilter { is_trashed: Some(true), ..BucketFilter::default() })
    }

    fn timeline(&self) -> Vec<String> {
        self.ids(&BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() })
    }

    fn album(&self, id: &str) -> Vec<String> {
        self.ids(&BucketFilter { album_id: Some(id.to_owned()), ..BucketFilter::default() })
    }
}

/// Waits until the queue is empty and the refresh that follows has confirmed it.
fn settled(library: &Library, events: &Receiver<Event>) {
    wait_for_queue(library, events, |queue| queue.pending == 0 && queue.held_up.is_none());
    let refreshed = wait_for(events, |event| matches!(event, Event::RefreshFinished | Event::RefreshFailed(..)));
    assert_eq!(refreshed, Event::RefreshFinished);
}

#[test]
#[ignore = "needs a throwaway server: mise run test:immich"]
fn every_change_reaches_the_server() {
    let server = Server::new();
    let (address, key) = self::server();
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in(&address, &key, false).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let keys: Vec<i64> = library.timeline(&Scope::Library).expect("timeline").iter().map(|row| row.key).collect();
    assert!(keys.len() >= 5, "the server has photos");
    let id = |key: i64| library.asset_id(key).expect("id");
    let (photo, other) = (keys[0], keys[1]);

    library.set_favorite(&[photo, other], true).expect("favorite");
    settled(&library, &events);
    let mut favorites = server.favorites();
    favorites.sort();
    let mut expected = vec![id(photo), id(other)];
    expected.sort();
    assert_eq!(favorites, expected);
    assert_eq!(library.timeline(&Scope::Favorites).expect("favorites").len(), 2);

    library.set_archived(&[keys[2]], true).expect("archive");
    settled(&library, &events);
    assert_eq!(server.archive(), [id(keys[2])]);
    library.set_archived(&[keys[2]], false).expect("unarchive");
    settled(&library, &events);
    assert_eq!(server.archive(), Vec::<String>::new());

    library.trash(&[keys[3]]).expect("trash");
    settled(&library, &events);
    assert_eq!(server.trash(), [id(keys[3])]);
    library.restore(&[keys[3]]).expect("restore");
    settled(&library, &events);
    assert_eq!(server.trash(), Vec::<String>::new());

    let album = server.runtime.block_on(server.client.create_album("Trip", &[])).expect("album");
    library.refresh();
    wait_for(&events, |event| *event == Event::RefreshFinished);
    library.add_to_album(&album.id, &[photo]).expect("add");
    settled(&library, &events);
    assert_eq!(server.album(&album.id), [id(photo)]);
    library.remove_from_album(&album.id, &[photo]).expect("remove");
    settled(&library, &events);
    assert_eq!(server.album(&album.id), Vec::<String>::new());

    library.set_description(photo, "Snow on the hills").expect("describe");
    settled(&library, &events);
    let details = server.runtime.block_on(server.client.asset(&id(photo))).expect("details");
    assert_eq!(details.description.as_deref(), Some("Snow on the hills"));

    let gone = id(keys[4]);
    library.trash(&[keys[4]]).expect("trash");
    library.empty_trash().expect("empty the trash");
    settled(&library, &events);
    assert!(!server.timeline().contains(&gone));
    assert_eq!(server.trash(), Vec::<String>::new());
    assert!(matches!(library.asset_id(keys[4]), Err(elea_library::Error::UnknownAsset)));
}

#[test]
#[ignore = "needs a throwaway server: mise run test:immich"]
fn a_change_the_server_rejects_is_undone() {
    let (address, key) = server();
    let directory = tempfile::tempdir().expect("temp dir");
    let (library, events) = open(&paths(&directory), &MemorySecrets::default());
    library.sign_in(&address, &key, false).expect("sign in");
    wait_for(&events, |event| *event == Event::RefreshFinished);
    let photo = library.timeline(&Scope::Library).expect("timeline")[0].key;
    let missing = "00000000-0000-4000-8000-000000000000";

    library.add_to_album(missing, &[photo]).expect("add");
    assert_eq!(library.timeline(&Scope::Album(missing.to_owned())).expect("shown at once").len(), 1);
    wait_for(&events, |event| matches!(event, Event::ChangeFailed(..)));
    assert_eq!(library.timeline(&Scope::Album(missing.to_owned())).expect("undone").len(), 0);
    assert_eq!(library.queue().expect("queue").pending, 0);
}
