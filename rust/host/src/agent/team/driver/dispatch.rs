use super::*;
impl Driver {
    pub(super) fn dispatch(&mut self, reply: Dispatch, waves: &mut VecDeque<Batch>) -> Result<(), Error> {
        let Dispatch {
            member,
            packet,
            mut pause,
            tools,
            settled,
        } = reply;
        let mut packet = match packet {
            Err(error) => {
                self.fail(member, error);
                return Ok(());
            }
            Ok(packet) => packet,
        };
        let delivery = self.delivery(member, &mut packet);
        if let Some(end) = packet.end {
            self.observe_end(member, &end.result);
            let delivered = self.listeners.finish(delivery);
            self.complete(
                member,
                State {
                    result: Some(end.result),
                    report: Some(end.report),
                    delivered,
                },
                settled,
            );
            return Ok(());
        }
        let store = pause
            .as_mut()
            .and_then(|wait| wait.store.take())
            .map(|tool| super::super::store::Job::bind(self, tool))
            .transpose()?;
        let port = self.port(member);
        let host = port.host.clone();
        let template = if tools.is_empty() && !packet.effects.iter().any(needs_template) {
            None
        } else {
            Some(self.core.template(member, &port.definition, tools)?)
        };
        let run = self
            .active
            .get_mut(&member)
            .ok_or_else(|| Error::host("inactive team member"))?;
        run.work.template = template;
        run.work.accept(&mut packet);
        if let Some(id) = run.work.maintenance()
            && let (_, Some(receipts)) = run.work.prepare_summary(id, self.core.maintenance(member)?, &host)?
        {
            waves.push_back(self.core.resume(member, receipts)?);
            return Ok(());
        }
        Self::launch(run, member, (host, &self.sender), (pause, delivery, store));
        Ok(())
    }

    pub(super) fn continue_summary(&mut self, member: Member) -> Result<(), Error> {
        let host = self.port(member).host.clone();
        let run = self
            .active
            .get_mut(&member)
            .ok_or_else(|| Error::host("inactive team member"))?;
        Self::launch(run, member, (host, &self.sender), (None, None, None));
        Ok(())
    }

    fn launch(
        run: &mut Activity,
        member: Member,
        (host, sender): (Arc<Resources>, &task::Mail),
        (pause, delivery, store): (
            Option<resident::Pause>,
            Option<super::super::progress::RunDelivery>,
            Option<super::super::store::Job>,
        ),
    ) {
        let invocation = Invocation {
            store,
            work: std::mem::take(&mut run.work),
            signals: run.signals.clone(),
            expires: run.expires,
            pause,
            delivery,
        };
        run.pending = Some(invocation.launch(member, host, sender.clone()));
    }

    fn delivery(
        &mut self,
        member: Member,
        packet: &mut crate::core::run_engine::agent::Packet,
    ) -> Option<super::super::progress::RunDelivery> {
        if let Some(permit) = self.active.get_mut(&member).and_then(|run| run.permit.as_mut()) {
            permit.dispatch(packet);
        }
        let observer = self.active.get(&member)?.observer;
        self.listeners
            .notify(observer)?
            .batch(self.core.address(member)?, std::mem::take(&mut packet.events))
    }

    fn observe_end(&self, member: Member, result: &Result<crate::Response, Error>) {
        if self.listeners.event.is_some()
            && let Some(activity) = self.active.get(&member)
            && let Some(name) = self.core.address(member)
            && let Some(event) = activity.observer.end(name, result)
        {
            self.listeners.emit(&event);
        }
    }
}
