//! Answers with bytes that lie with the originals, on a share that may go away while they are sent.

use axum::body::{Body, HttpBody};
use axum::response::Response;
use futures_util::{StreamExt, stream};
use tokio::runtime::Handle;

use crate::error::Error;
use crate::originals::reach::{Away, Reach};
use crate::state::AppState;

/// Passes on what `answer` reads of the originals; `missing` tells that there is nothing.
pub(super) async fn lend(
    state: &AppState,
    missing: Error,
    answer: impl Future<Output = Option<Response>> + Send + 'static,
) -> Result<Response, Error> {
    let reach = state.storage().reach();
    if !reach.is_watched() {
        return answer.await.ok_or(missing);
    }
    let served = async {
        // Even closing a file waits for the share, so all of it happens where that holds nobody up.
        let runtime = Handle::current();
        let answer = tokio::task::spawn_blocking(move || runtime.block_on(answer)).await.map_err(Error::internal)?;
        match answer {
            Some(response) if response.status().is_server_error() => Err(Error::internal("a file cannot be read")),
            answer => answer.ok_or(missing),
        }
    };
    let response = reach.using(served).await?;
    Ok(response.map(|body| if body.is_end_stream() { body } else { until_gone(body, reach.clone()) }))
}

/// The same body, which breaks off once the originals are out of reach.
fn until_gone(body: Body, reach: Reach) -> Body {
    let body = reach.aside(body.into_data_stream());
    Body::from_stream(stream::unfold(Some((body, reach)), |rest| async move {
        let (mut body, reach) = rest?;
        tokio::select! {
            chunk = body.next() => chunk.map(|chunk| (chunk, Some((body, reach)))),
            () = reach.gone() => Some((Err(axum::Error::new(Away)), None)),
        }
    }))
}
