use super::*;
impl Driver {
    pub(in crate::agent::team) fn inbox(&mut self, member: Member) -> Option<crate::agent::lifecycle::Inbox> {
        if !self.port(member).host.handlers.has_background_hooks() {
            return None;
        }
        Some(self.inboxes.entry(member.session()).or_default().clone())
    }

    pub(super) fn deliver(core: &mut resident::Team, member: Member, work: &Work) -> Result<(), Error> {
        let Some(queue) = &work.tools.requests.inbox else {
            return Ok(());
        };
        let replies = queue.drain()?;
        if !replies.is_empty() {
            core.submit_background(member, replies)?;
        }
        Ok(())
    }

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
            let state = State {
                result: Some(end.result),
                report: Some(end.report),
                delivered: None,
            };
            return self.end_worker((member, settled), (state, delivery), waves);
        }
        let store = super::super::board::Job::bind(self, member, pause.as_mut())?;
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
        if let Some(port) = run.work.tools.programs.as_mut() {
            port.capture(self.core.program_session(member)?.program_start(&mut packet));
        }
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

    pub(super) fn continue_program(
        &mut self,
        member: Member,
        input: crate::agent::program::Input,
    ) -> Result<(), Error> {
        let host = self.port(member).host.clone();
        let run = self
            .active
            .get_mut(&member)
            .ok_or_else(|| Error::host("inactive team member"))?;
        let driver = run
            .work
            .tools
            .programs
            .as_mut()
            .and_then(|port| port.resident.as_mut())
            .ok_or_else(|| Error::host("missing program port"))?;
        let events = driver.advance(input, &mut self.core.program_session(member)?, &host)?;
        let delivery = self
            .listeners
            .notify(run.observer)
            .and_then(|listener| listener.batch(self.core.address(member)?, events));
        Self::launch(run, member, (host, &self.sender), (None, delivery, None));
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
            Option<super::super::board::Job>,
        ),
    ) {
        let invocation = Invocation {
            store,
            work: std::mem::take(&mut run.work),
            signals: run.signals.clone(),
            expires: run.expires,
            pause,
            delivery,
            events: run.stream.as_ref().and_then(super::super::progress::Sink::port),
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

    pub(in crate::agent::team) async fn resume_deadline(&mut self, clock: resident::WakeClock) -> Result<(), Error> {
        let now = self.now();
        let (action, batch) = self.core.wake_elapsed(clock, now.clone())?;
        match action {
            resident::WakeExpiry::Notify(event) => {
                self.listeners.emit(&event);
            }
            resident::WakeExpiry::Interrupt(member) if self.active.contains_key(&member) => {
                let work = self.stopped(member).await?;
                let interrupted = self.core.expire(member, now, work)?;
                self.drive(interrupted).await?;
            }
            _ => {}
        }
        self.drive(batch).await
    }

    pub(super) fn prepare_member(&mut self, member: Member) -> Result<Work, Error> {
        let mut work = Work::default();
        work.tools.requests.inbox = self.inbox(member);
        let port = self.port(member).clone();
        work.tools.overrides = self
            .core
            .implementations(member, port.overrides.as_deref().unwrap_or(&port.host.tools))?
            .or(port.overrides);
        Ok(work)
    }

    pub(super) fn begin_observer(
        &mut self,
        member: Member,
        observer: resident::TeamObserver,
    ) -> Result<(Option<super::super::progress::Sink>, Option<Instant>), Error> {
        let expires = self
            .core
            .run_timeout(member, observer, self.now())
            .map(|duration| Instant::now() + duration);
        if self.listeners.event.is_some()
            && let Some(name) = self.core.address(member)
            && let Some(event) = observer.start(name)
        {
            self.listeners.emit(&event);
        }
        let stream = if self.listeners.forwards_worker(observer) {
            self.core.observe_worker(member)?;
            Some(super::super::progress::Sink::start())
        } else {
            None
        };
        Ok((stream, expires))
    }

    fn end_worker(
        &mut self,
        (member, settled): (Member, bool),
        (mut state, delivery): (State, Option<super::super::progress::RunDelivery>),
        waves: &mut VecDeque<Batch>,
    ) -> Result<(), Error> {
        if let Some(run) = self.active.get_mut(&member)
            && let Some(stream) = run.stream.take()
        {
            run.draining = Some(Box::new(state));
            if self.closed {
                self.listeners.drain_worker(stream, delivery);
                waves.push_back(self.finish_observer(member)?);
            } else {
                run.pending = Some(task::Pending::drain(member, self.sender.clone(), stream, delivery));
            }
        } else {
            state.delivered = self.listeners.finish(delivery);
            self.complete(member, state, settled);
        }
        Ok(())
    }

    pub(super) fn finish_observer(&mut self, member: Member) -> Result<Batch, Error> {
        let state = self
            .active
            .get_mut(&member)
            .and_then(|run| run.draining.take())
            .ok_or_else(|| Error::host("missing worker delivery"))?;
        let expired = self
            .active
            .get(&member)
            .and_then(|run| run.expires)
            .is_some_and(|at| at <= Instant::now());
        let (settled, batch) = self.core.worker_delivery(member, self.now(), expired)?;
        self.complete(member, *state, settled);
        Ok(batch)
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
