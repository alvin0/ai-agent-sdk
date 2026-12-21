use super::{SseError, SseEvent, SseLimits, parser::Parser};
use crate::io::{AbortSignal, ByteStream, HostError};
use std::collections::VecDeque;

/// Parse an SSE body independently of an HTTP request.
pub async fn parse_sse(
    body: impl ByteStream,
    (limits, signal): (&SseLimits, &AbortSignal),
    activity: impl AsyncFnMut() -> Result<(), HostError>,
    mut emit: impl AsyncFnMut(SseEvent) -> Result<(), HostError>,
) -> Result<(), SseError> {
    parse_sse_batches(body, (limits, signal), activity, async |pending| {
        while let Some(event) = pending.pop_front() {
            emit(event).await?;
        }
        Ok(())
    })
    .await
}

async fn parse_sse_batches(
    mut body: impl ByteStream,
    (limits, signal): (&SseLimits, &AbortSignal),
    mut activity: impl AsyncFnMut() -> Result<(), HostError>,
    mut emit: impl AsyncFnMut(&mut VecDeque<SseEvent>) -> Result<(), HostError>,
) -> Result<(), SseError> {
    let mut parser = Parser::new(limits);
    let mut pending = VecDeque::new();
    loop {
        let Some(bytes) = signal.race(body.next_chunk()).await? else {
            parser.finish(&mut pending)?;
            break;
        };
        if !bytes.is_empty() {
            activity().await?;
        }
        let mut comments = 0;
        let result = parser.feed(&bytes, &mut pending, &mut || comments += 1);
        for _ in 0..comments {
            activity().await?;
        }
        result?;
        emit(&mut pending).await?;
    }
    emit(&mut pending).await?;
    Ok(())
}
