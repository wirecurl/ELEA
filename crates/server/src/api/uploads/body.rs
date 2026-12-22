//! A request body read as a byte stream, so uploads stream to disk instead of being buffered.

use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, ready};

use axum::body::{Body, Bytes, HttpBody};
use tokio::io::{AsyncRead, ReadBuf};

/// Reads a body's data frames and ignores trailers. A body that fails, such as one whose client went away, reads
/// as [`io::ErrorKind::ConnectionAborted`].
#[derive(Debug)]
pub(super) struct BodyReader {
    body: Body,
    chunk: Bytes,
}

impl BodyReader {
    pub(super) fn new(body: Body) -> Self {
        Self { body, chunk: Bytes::new() }
    }
}

impl AsyncRead for BodyReader {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        loop {
            if !self.chunk.is_empty() {
                let count = self.chunk.len().min(buf.remaining());
                let taken = self.chunk.split_to(count);
                buf.put_slice(&taken);
                return Poll::Ready(Ok(()));
            }
            match ready!(Pin::new(&mut self.body).poll_frame(cx)) {
                None => return Poll::Ready(Ok(())),
                Some(Err(error)) => return Poll::Ready(Err(io::Error::new(io::ErrorKind::ConnectionAborted, error))),
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
                        self.chunk = data;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io;
    use std::pin::Pin;
    use std::task::{Context, Poll};

    use axum::body::{Body, Bytes, HttpBody};
    use http_body::Frame;
    use tokio::io::AsyncReadExt;

    use super::BodyReader;

    /// A body that yields the given frames, then ends.
    struct Frames(VecDeque<Result<Bytes, io::Error>>);

    impl HttpBody for Frames {
        type Data = Bytes;
        type Error = io::Error;

        fn poll_frame(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
            Poll::Ready(self.0.pop_front().map(|frame| frame.map(Frame::data)))
        }
    }

    fn body(frames: Vec<Result<Bytes, io::Error>>) -> Body {
        Body::new(Frames(frames.into()))
    }

    #[tokio::test]
    async fn reads_every_chunk_in_order_through_a_small_buffer() {
        let frames = vec![Ok(Bytes::from_static(b"hello ")), Ok(Bytes::new()), Ok(Bytes::from_static(b"world"))];
        let mut reader = BodyReader::new(body(frames));
        let mut buffer = [0; 4];
        let mut read = Vec::new();

        loop {
            let count = reader.read(&mut buffer).await.expect("read");
            if count == 0 {
                break;
            }
            read.extend_from_slice(&buffer[..count]);
        }

        assert_eq!(read, b"hello world");
    }

    #[tokio::test]
    async fn a_failing_body_reads_as_an_aborted_connection() {
        let mut reader = BodyReader::new(body(vec![Ok(Bytes::from_static(b"part")), Err(io::Error::other("reset"))]));
        let mut read = Vec::new();

        let error = reader.read_to_end(&mut read).await.expect_err("fails");

        assert_eq!((error.kind(), read.as_slice()), (io::ErrorKind::ConnectionAborted, &b"part"[..]));
    }
}
