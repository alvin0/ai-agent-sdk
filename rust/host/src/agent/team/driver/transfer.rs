//! Run SessionEnd outside the roster lock after the last run or transport effect settles.
use super::super::Team;
use super::{Driver, Error, Member, Resources, Worker, resident};
use crate::core::run_engine::agent::{HookBatch, ending::Ending};
use std::sync::Arc;

pub(super) struct End(Arc<Resources>, HookBatch, Ending);

impl End {
    pub(super) async fn run(self) -> Result<(), Error> {
        self.0.handlers.end_generation(Some((self.1, self.2))).await
    }
}

impl Team {
    /// Detach an idle worker or linked peer by its current name. The lead stays with the team.
    /// Transferred workers keep their last result and no longer receive SessionEnd from this team.
    pub async fn detach(&self, name: &str) -> Result<(), Error> {
        let mut driver = self.inner.lock().await;
        driver.check()?;
        match driver.core.release_address(name)? {
            resident::ReleaseAddress::Unlink(id) => {
                driver.core.unlink(id)?;
                driver.links.forget(id);
                Ok(())
            }
            resident::ReleaseAddress::Transfer(member) => driver.transfer(member),
        }
    }

    /// Detach an idle worker. Its external owner takes over SessionEnd. Its final result stays readable.
    pub async fn detach_worker(&self, worker: &Worker) -> Result<(), Error> {
        let mut driver = self.inner.lock().await;
        let member = driver.attached(worker)?;
        driver.transfer(member)
    }

    /// Remove a settled worker and its roster entry. Fails if the worker is still running.
    pub async fn remove_worker(&self, worker: &Worker) -> Result<(), Error> {
        self.release_worker(worker, true).await
    }

    pub(in crate::agent::team) async fn release_worker(&self, worker: &Worker, idle: bool) -> Result<(), Error> {
        let end = self.inner.lock().await.close_worker(worker, idle).await?;
        if let Some(effect) = end {
            effect.run().await?;
        }
        Ok(())
    }
}

impl Worker {
    /// Whether this worker has closed or its owning team has gone away.
    pub async fn is_closed(&self) -> bool {
        let Some(team) = self.team.upgrade() else { return true };
        let driver = team.lock().await;
        driver.closed || driver.attached(self).is_err()
    }
}

impl Driver {
    fn transfer(&mut self, member: Member) -> Result<(), Error> {
        let running = self.work(Some(member)).busy();
        self.core.transfer(member, running, self.now())?;
        self.inboxes.remove(&member.session());
        self.publish();
        Ok(())
    }

    fn ending(&mut self, member: Member) -> Result<Option<End>, Error> {
        Ok(self
            .core
            .end_worker(member)?
            .map(|(batch, reply)| End(self.port(member).host.clone(), batch, reply)))
    }

    pub(super) fn take_endings(&mut self) -> Result<Vec<End>, Error> {
        self.core
            .ending_members()
            .into_iter()
            .filter_map(|member| self.ending(member).transpose())
            .collect()
    }

    async fn close_worker(&mut self, worker: &Worker, idle: bool) -> Result<Option<End>, Error> {
        let member = self.attached(worker)?;
        if idle {
            let result = self
                .core
                .remove_worker(member, self.active.contains_key(&member), self.now())?;
            let end = result.map(|(batch, reply)| End(self.port(member).host.clone(), batch, reply));
            self.workers.retire(member.session());
            self.inboxes.remove(&member.session());
            self.results.retain(|id, _| !id.same_session(member));
            self.publish();
            return Ok(end);
        }
        let mut close = resident::WorkerClose::default();
        let mut end = None;
        while let Some(step) = close.advance() {
            match step {
                resident::WorkerStep::Cancel => {
                    self.core.begin_close(member)?;
                    self.cancel_local(member, "worker closed").await?;
                }
                resident::WorkerStep::Settle { retain: false } => {
                    end = self.ending(member)?;
                    let batch = self.core.close(member, self.now())?;
                    self.inboxes.remove(&member.session());
                    self.drive(batch).await?;
                }
                _ => return Err(Error::host("unexpected worker lifecycle effect")),
            }
        }
        Ok(end)
    }
}
