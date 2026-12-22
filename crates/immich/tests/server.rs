//! Write paths against a real, throwaway Immich server. Run them with `mise run test:immich`.

use elea_immich::{Access, ApiKey, AssetChanges, BucketFilter, Client, Error, TimelineAsset, Visibility};

fn client(access: Access) -> Client {
    let server = std::env::var("ELEA_TEST_IMMICH_SERVER").expect("ELEA_TEST_IMMICH_SERVER; run mise run test:immich");
    let key = std::env::var("ELEA_TEST_IMMICH_KEY").expect("ELEA_TEST_IMMICH_KEY; run mise run test:immich");
    let base = elea_immich::parse_server_address(&server).expect("address");
    Client::new(base, ApiKey::new(&key).expect("key"), access).expect("client")
}

async fn assets(client: &Client, filter: BucketFilter) -> Vec<TimelineAsset> {
    let mut assets = Vec::new();
    for bucket in client.time_buckets(&filter).await.expect("buckets") {
        assets.extend(client.time_bucket(&filter, bucket.month).await.expect("bucket"));
    }
    assets
}

async fn find(client: &Client, id: &str) -> Option<TimelineAsset> {
    for filter in [
        BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() },
        BucketFilter { visibility: Some(Visibility::Archive), ..BucketFilter::default() },
        BucketFilter { is_trashed: Some(true), ..BucketFilter::default() },
    ] {
        if let Some(asset) = assets(client, filter).await.into_iter().find(|asset| asset.id == id) {
            return Some(asset);
        }
    }
    None
}

async fn timeline_ids(client: &Client) -> Vec<String> {
    let filter = BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() };
    assets(client, filter).await.into_iter().map(|asset| asset.id).collect()
}

#[tokio::test]
#[ignore = "needs a throwaway server: mise run test:immich"]
async fn a_read_only_client_changes_nothing() {
    let reader = client(Access::ReadOnly);
    let ids = timeline_ids(&reader).await;
    assert!(!ids.is_empty(), "the server has photos");
    assert_eq!(reader.visible_asset_count().await.expect("count"), u64::try_from(ids.len()).expect("small"));
    assert!(reader.features().await.expect("features").trash);
    let favorite = AssetChanges { is_favorite: Some(true), ..AssetChanges::default() };

    assert!(matches!(reader.update_assets(&ids, &favorite).await, Err(Error::ReadOnly)));
    assert!(matches!(reader.trash_assets(&ids).await, Err(Error::ReadOnly)));
    assert!(matches!(reader.delete_assets_permanently(&ids).await, Err(Error::ReadOnly)));
    assert!(matches!(reader.create_album("Never", &ids).await, Err(Error::ReadOnly)));

    let after =
        assets(&reader, BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() }).await;
    assert_eq!(after.len(), ids.len());
    assert!(after.iter().all(|asset| !asset.is_favorite));
    assert_eq!(reader.albums().await.expect("albums").len(), 0);
}

#[tokio::test]
#[ignore = "needs a throwaway server: mise run test:immich"]
async fn changes_reach_the_server() {
    let client = client(Access::ReadWrite);
    let ids = timeline_ids(&client).await;
    let (first, both, last) = (&ids[..1], &ids[..2], &ids[ids.len() - 1..]);

    let changes = AssetChanges {
        is_favorite: Some(true),
        visibility: Some(Visibility::Archive),
        description: Some("Snow on the hills".to_owned()),
    };
    client.update_assets(both, &changes).await.expect("update");
    let asset = find(&client, &ids[0]).await.expect("still there");
    assert!(asset.is_favorite);
    assert_eq!(asset.visibility, Visibility::Archive);
    assert_eq!(client.asset(&ids[1]).await.expect("details").description.as_deref(), Some("Snow on the hills"));

    let back = AssetChanges { is_favorite: Some(false), visibility: Some(Visibility::Timeline), description: None };
    client.update_assets(both, &back).await.expect("update back");
    let asset = find(&client, &ids[1]).await.expect("still there");
    assert!(!asset.is_favorite);
    assert_eq!(asset.visibility, Visibility::Timeline);

    let album = client.create_album("Trip", first).await.expect("album");
    client.add_to_album(&album.id, both).await.expect("add, one already in it");
    let members = BucketFilter { album_id: Some(album.id.clone()), ..BucketFilter::default() };
    assert_eq!(assets(&client, members.clone()).await.len(), 2);
    client.remove_from_album(&album.id, both).await.expect("remove");
    client.remove_from_album(&album.id, both).await.expect("removing again is no failure");
    assert_eq!(assets(&client, members).await.len(), 0);
    client.delete_album(&album.id).await.expect("delete album");

    client.trash_assets(first).await.expect("trash");
    assert!(find(&client, &ids[0]).await.expect("in the trash").is_trashed);
    client.restore_assets(first).await.expect("restore");
    assert!(!find(&client, &ids[0]).await.expect("restored").is_trashed);

    client.trash_assets(last).await.expect("trash");
    client.delete_assets_permanently(last).await.expect("delete");
    assert!(find(&client, &last[0]).await.is_none());
}
