//! Keep the same provider and handler futures across cancelled polls of Run::next.
use super::{Packet, Run, agent};
use crate::{
    Error,
    agent::{RequestTemplate, callbacks::Task},
    core::run_engine::Completion,
};

pub(super) struct Driver {
    id: String,
    ready: bool,
    discovery: Option<Task<Result<RequestTemplate, Error>>>,
    activation: Option<Task<Completion>>,
    pending: Option<agent::Receipts>,
}

impl Driver {
    pub(super) fn new(id: String) -> Box<Self> {
        Box::new(Self {
            id,
            ready: false,
            discovery: None,
            activation: None,
            pending: None,
        })
    }

    fn running(&self) -> bool {
        self.discovery.is_some() || self.activation.is_some()
    }

    fn issue(&mut self, host: &super::Resources, batch: Option<agent::HookBatch>) -> Result<(), Error> {
        self.activation = batch.map(|wave| host.handlers.fire(wave, None)).transpose()?;
        Ok(())
    }

    async fn wait(
        &mut self,
        host: &super::Resources,
        state: &mut agent::Session,
        work: &mut super::Work,
    ) -> Result<(), Error> {
        if let Some(task) = &mut self.discovery {
            work.template = Some(task.await?);
            self.discovery = None;
            self.ready = true;
            state.skills_prepared();
            self.issue(host, state.skill_hooks(&self.id, None)?)?;
        }
        while let Some(task) = &mut self.activation {
            let reply = task.await;
            self.issue(host, state.skill_hooks(&self.id, Some(reply))?)?;
        }
        Ok(())
    }
}

impl Run<'_> {
    pub(super) fn prepare_skills(&mut self) {
        let Some(driver) = &mut self.skills else { return };
        if driver.ready {
            return;
        }
        let Some(request) = self.state.discover_skills() else {
            return;
        };
        let template = self.work.template.as_ref().unwrap_or(&self.host.requests).clone();
        driver.discovery = Some(Box::pin(async move {
            let timeout = request.timeout();
            let task = request.perform(template);
            match timeout {
                Some(limit) => tokio::time::timeout(limit, task).await.map_err(|_| Error::deadline())?,
                None => task.await,
            }
        }));
    }

    pub(super) async fn wait_for_skills(&mut self) -> Result<Option<Packet>, Error> {
        let Some(driver) = &mut self.skills else {
            return Ok(None);
        };
        if driver.running() {
            tokio::select! {
                biased;
                error=self.signals.interrupted()=>return Err(error),
                prepared=driver.wait(self.host,self.state,&mut self.work)=>prepared?,
            }
        }
        driver
            .pending
            .take()
            .map(|receipts| self.finish_receipts(receipts))
            .transpose()
    }

    pub(super) async fn complete_step(&mut self, receipts: agent::Receipts) -> Result<Packet, Error> {
        if let Some(driver) = &mut self.skills
            && let Some(batch) = self.state.activated_skills(&driver.id, &receipts)?
        {
            driver.issue(self.host, Some(batch))?;
            driver.pending = Some(receipts);
            return self
                .wait_for_skills()
                .await?
                .ok_or_else(|| Error::host("missing skill receipts"));
        }
        self.finish_receipts(receipts)
    }

    pub(super) fn finish_receipts(&mut self, receipts: agent::Receipts) -> Result<Packet, Error> {
        self.host.handlers.deliver_hooks(self.state)?;
        self.state.resume(receipts)
    }
}
