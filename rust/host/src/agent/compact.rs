//! One foreground summary, with a deadline covering the complete provider stream.
use super::{Session, cancellation::Signals};
use crate::{Compacted, Error};
use std::time::Duration;

impl Session {
    /// Replace an eligible prefix by a shorter checkpoint from this session's provider.
    /// Returns None without dispatching the provider when there is no eligible prefix.
    pub async fn compact(&mut self, timeout: Duration) -> Result<Option<Compacted>, Error> {
        let host = &self.resources;
        let permit = host.owner.as_ref().map(|owner| owner.acquire()).transpose()?;
        let mut signals = Signals::default();
        signals.start(Some(host.requests.summary_timeout(timeout)))?;
        signals.parent = permit.as_ref().map(|permit| permit.signal());
        signals.check()?;
        let prepared = self
            .state
            .begin_compaction(&host.requests, host.identity::<16>()?, host.clock.now())?;
        let Some((mut request, mut pending)) = prepared else {
            return Ok(None);
        };
        signals.local = request.cancel.clone();
        signals.check()?;
        pending.track_attempts(&mut request, host.clock.clone());
        let mut stream = host.summary.stream(request);
        loop {
            let item = tokio::select! {
                biased;
                error=signals.interrupted()=>return Err(error),
                item=stream.next()=>item,
            };
            let Some(chunk) = item else { break };
            pending.push(chunk?)?;
        }
        pending.commit(host.clock.now()).map(Some)
    }
}
