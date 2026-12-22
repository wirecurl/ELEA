use std::collections::HashMap;
use std::sync::Arc;

use elea_immich::{BucketFilter, Client, TimelineAsset, Visibility};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::error::{Error, Result};
use crate::store::Snapshot;

/// Months fetched at the same time; enough to hide latency without crowding the server.
const PARALLEL_MONTHS: usize = 6;

/// Reads everything the store mirrors. Nothing is applied unless all of it arrived.
pub(crate) async fn snapshot(client: &Client) -> Result<Snapshot> {
    let timeline = BucketFilter { visibility: Some(Visibility::Timeline), ..BucketFilter::default() };
    let archive = BucketFilter { visibility: Some(Visibility::Archive), ..BucketFilter::default() };
    let trash = BucketFilter { is_trashed: Some(true), ..BucketFilter::default() };

    let (timeline, archive, trash, albums, people, memories) = tokio::try_join!(
        assets(client, timeline),
        assets(client, archive),
        assets(client, trash),
        async { Ok::<_, Error>(client.albums().await?) },
        async { Ok::<_, Error>(client.people().await?) },
        async { Ok::<_, Error>(client.memories().await?) },
    )?;

    // An asset can show up in more than one request while it changes; the trash wins.
    let mut by_id: HashMap<String, TimelineAsset> = HashMap::new();
    for asset in timeline.into_iter().chain(archive).chain(trash) {
        by_id.insert(asset.id.clone(), asset);
    }
    Ok(Snapshot { assets: by_id.into_values().collect(), albums, people, memories })
}

/// The ids of the assets matching a filter, such as the members of an album.
pub(crate) async fn asset_ids(client: &Client, filter: BucketFilter) -> Result<Vec<String>> {
    Ok(assets(client, filter).await?.into_iter().map(|asset| asset.id).collect())
}

async fn assets(client: &Client, filter: BucketFilter) -> Result<Vec<TimelineAsset>> {
    let buckets = client.time_buckets(&filter).await?;
    let permits = Arc::new(Semaphore::new(PARALLEL_MONTHS));
    let filter = Arc::new(filter);
    let mut months = JoinSet::new();
    for bucket in buckets {
        let (client, filter, permits) = (client.clone(), Arc::clone(&filter), Arc::clone(&permits));
        months.spawn(async move {
            let _permit = permits.acquire_owned().await.expect("the semaphore is never closed");
            client.time_bucket(&filter, bucket.month).await
        });
    }
    let mut assets = Vec::new();
    while let Some(month) = months.join_next().await {
        match month {
            Ok(Ok(mut month)) => assets.append(&mut month),
            Ok(Err(error)) => return Err(error.into()),
            Err(join) => std::panic::resume_unwind(join.into_panic()),
        }
    }
    Ok(assets)
}
