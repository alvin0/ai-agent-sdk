use super::*;
use crate::core::observability::pipeline::sdk::{
    Targets,
    drain::{Pass, Step},
};
use std::sync::atomic::AtomicUsize;
use tokio::{sync::Notify, task::JoinHandle, time::sleep};

pub(super) struct Owner {
    state: Arc<State>,
    worker: Mutex<Option<JoinHandle<Result<()>>>>,
    handle: Option<tokio::runtime::Handle>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        if let Ok(Some(task)) = self.worker.get_mut().map(Option::take) {
            task.abort();
        }
    }
}

pub(super) struct State {
    pub(super) queue: Mutex<Queue>,
    sinks: Vec<ObservationExporterRegistration>,
    serial: tokio::sync::Mutex<Option<FlushResult>>,
    pub(super) clock: System,
    pub(super) sequence: AtomicU64,
    notify: Notify,
    waiting: AtomicUsize,
}

struct Waiting<'a>(&'a AtomicUsize);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Owner {
    pub(super) fn new(queue: Queue, sinks: Vec<ObservationExporterRegistration>) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::new(State {
                queue: Mutex::new(queue),
                sinks,
                serial: Default::default(),
                clock: Default::default(),
                sequence: AtomicU64::new(1),
                notify: Notify::new(),
                waiting: AtomicUsize::new(0),
            }),
            handle: tokio::runtime::Handle::try_current().ok(),
            worker: Mutex::new(None),
        })
    }

    pub(super) fn request(&self) -> Result<()> {
        let mut running = lock(&self.worker)?;
        if self.sinks.is_empty() || lock(&self.queue)?.closing() {
            return Ok(());
        }
        if running.as_ref().is_none_or(JoinHandle::is_finished)
            && let Some(handle) = self
                .handle
                .clone()
                .or_else(|| tokio::runtime::Handle::try_current().ok())
        {
            *running = Some(handle.spawn(self.state.clone().background()));
        }
        self.notify.notify_one();
        Ok(())
    }

    pub(super) async fn explicit(&self, targets: Targets, closing: bool) -> Result<FlushResult> {
        self.waiting.fetch_add(1, Ordering::AcqRel);
        let waiting = Waiting(&self.waiting);
        let mut serial = self.serial.lock().await;
        drop(waiting);
        if let Some(result) = *serial {
            return if closing {
                Ok(result)
            } else {
                Err(DeliveryError::new("observability is closed"))
            };
        }
        let budget = {
            let queue = lock(&self.queue)?;
            if closing { queue.shutdown_ms } else { queue.flush_ms }
        };
        let deadline = Instant::now() + Duration::from_millis(budget);
        let mut result = self.pass(targets, false, deadline).await?;
        if closing {
            self.close_sinks(deadline, &mut result).await?;
            *serial = Some(result);
            if let Some(task) = lock(&self.worker)?.take() {
                task.abort();
            }
        } else {
            self.request()?;
        }
        Ok(result)
    }
    async fn close_sinks(&self, deadline: Instant, result: &mut FlushResult) -> Result<()> {
        for sink in self.sinks.iter().rev() {
            if !sink.finish(true, deadline).await {
                lock(&self.queue)?.failure(&sink.info)?;
                result.complete = false;
            }
        }
        lock(&self.queue)?.close()?;
        Ok(())
    }
}

impl std::ops::Deref for Owner {
    type Target = State;
    fn deref(&self) -> &State {
        &self.state
    }
}

impl State {
    async fn background(self: Arc<Self>) -> Result<()> {
        let mut force = false;
        loop {
            match self.next(force)? {
                Step::Idle => {
                    force = false;
                    self.notify.notified().await;
                }
                Step::Wake(ms) => tokio::select! {
                    _=self.notify.notified()=>force=false,
                    _=sleep(Duration::from_secs_f64(ms/1000.))=>force=true,
                },
                Step::Deliver(targets) => {
                    self.work(targets).await?;
                    tokio::task::yield_now().await;
                }
            }
        }
    }

    fn next(&self, force: bool) -> Result<Step> {
        lock(&self.queue)?.step(self.clock.now().elapsed_ms, force)
    }

    async fn work(&self, targets: Targets) -> Result<()> {
        let serial = self.serial.lock().await;
        if serial.is_some() || lock(&self.queue)?.closing() {
            return Ok(());
        }
        let ms = lock(&self.queue)?.flush_ms;
        let deadline = Instant::now() + Duration::from_millis(ms);
        self.pass(targets, true, deadline).await?;
        Ok(())
    }

    async fn pass(&self, targets: Targets, background: bool, deadline: Instant) -> Result<FlushResult> {
        let mut pass = lock(&self.queue)?.begin(targets, background)?;
        let mut ok = true;
        for sink in &self.sinks {
            if lock(&self.queue)?.skip(&mut pass, &sink.info, self.clock.now().elapsed_ms)? {
                continue;
            }
            if !self.deliver(&mut pass, sink, deadline).await? {
                break;
            }
            if !background && Instant::now() < deadline && !sink.finish(false, deadline).await {
                lock(&self.queue)?.failure(&sink.info)?;
                ok = false;
            }
        }
        let mut result = lock(&self.queue)?.finish(pass, self.clock.now().elapsed_ms, Instant::now() >= deadline)?;
        result.complete &= ok;
        Ok(result)
    }

    async fn deliver(
        &self,
        pass: &mut Pass,
        sink: &ObservationExporterRegistration,
        deadline: Instant,
    ) -> Result<bool> {
        loop {
            if pass.yield_to(self.waiting.load(Ordering::Acquire) > 0) || Instant::now() >= deadline {
                return Ok(false);
            }
            let job = lock(&self.queue)?.select(pass, &sink.info, id::<16>()?)?;
            let Some(job) = job else { return Ok(true) };
            let reply = sink.deliver(&job.batch, deadline).await;
            let mut queue = lock(&self.queue)?;
            let moment = self.clock.now();
            if queue.acknowledge(pass, &job, (reply, moment.at.clone()))? {
                continue;
            }
            if queue.fail(pass, job, moment.elapsed_ms)? {
                queue.diagnostic(
                    &sink.info,
                    LogPoint {
                        moment,
                        id: id::<16>()?,
                        sequence: self.sequence.fetch_add(1, Ordering::Relaxed),
                        trace_id: id::<16>()?,
                        span_id: id::<8>()?,
                        fields: Map::new(),
                    },
                )?;
            }
            return Ok(true);
        }
    }
}
