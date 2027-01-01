//! Each outstanding effect owns its future and its timer. Only a completed
//! task notifies the team. No roster scan or retry loop is required.
use super::super::{program, run::run_status};
use super::{Member, Resources, Signals, Work, resident::Pause, result::State};
use crate::runtime::Permit;
use crate::{Cancel, Error, core::run_engine::agent::Receipts};
use std::{future::pending, sync::Arc, time::Duration};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{Instant, sleep, sleep_until},
};

pub(super) type Mail = mpsc::UnboundedSender<Notice>;

pub(super) struct Notice {
    pub(super) member: Member,
    pub(super) token: Arc<()>,
}

struct Notify(Mail, Option<Notice>);

impl Drop for Notify {
    fn drop(&mut self) {
        if let Some(notice) = self.1.take() {
            let _ = self.0.send(notice);
        }
    }
}

pub(super) struct Pending {
    token: Arc<()>,
    task: Option<JoinHandle<Ready>>,
}

pub(super) struct Ready {
    pub(super) work: Work,
    pub(super) result: Result<Receipt, Error>,
}

pub(super) enum Receipt {
    Performed(Receipts),
    Child(Box<program::Input>),
    Summarized,
    Timer(Pause),
    Expired,
    Observed,
}

impl Receipt {
    pub(super) fn projects_hooks(&self) -> bool {
        match self {
            Self::Performed(_) => true,
            Self::Child(input) => input.is_receipt(),
            _ => false,
        }
    }
}

pub(super) struct Invocation {
    pub(super) work: Work,
    pub(super) signals: Arc<Signals>,
    pub(super) expires: Option<Instant>,
    pub(super) pause: Option<Pause>,
    pub(super) store: Option<super::board::Job>,
    pub(super) delivery: Option<super::progress::RunDelivery>,
    pub(super) events: Option<mpsc::Sender<super::progress::RunDelivery>>,
}

impl Invocation {
    pub(super) fn launch(self, member: Member, host: Arc<Resources>, sender: Mail) -> Pending {
        let token = Arc::new(());
        let notify = Notify(
            sender,
            Some(Notice {
                member,
                token: token.clone(),
            }),
        );
        let task = tokio::spawn(async move {
            let _notify = notify;
            self.perform(&host).await
        });
        Pending {
            token,
            task: Some(task),
        }
    }

    async fn perform_member(&mut self, host: &Resources) -> Result<Receipt, Error> {
        let driver = self.work.tools.programs.as_mut().and_then(|port| port.resident.take());
        let Some(mut driver) = driver else {
            return self.work.perform(host, &self.signals).await.map(Receipt::Performed);
        };
        let result = tokio::select! {
            biased;
            batch=self.work.perform(host,&self.signals)=>batch.map(Receipt::Performed),
            input=driver.next(host,&self.signals)=>input.map(|input|Receipt::Child(Box::new(input))),
        };
        let port = self
            .work
            .tools
            .programs
            .as_mut()
            .ok_or_else(|| Error::host("missing program port"))?;
        port.resident = Some(driver);
        result
    }

    async fn perform(mut self, host: &Resources) -> Ready {
        let signals = self.signals.clone();
        let result = tokio::select! {
            biased;
            error=signals.interrupted()=>Err(error),
            ()=deadline(self.expires)=>Ok(Receipt::Expired),
            receipt=async{
                if let Some(delivery) = self.delivery.take() {
                    if let Some(sender) = self.events.take() {
                        let _ = sender.send(delivery).await;
                    } else {
                        delivery.perform().await;
                    }
                }
                if let Some(job)=self.store.take(){ return job.perform(host).await.map(Receipt::Performed); }
                if let Some(wait)=self.pause.take(){
                    return timer(wait).await;
                }
                if let Some(summary)=&mut self.work.summary {
                    summary.perform(host,&self.signals,self.work.tools.requests.inbox.as_ref()).await?;
                    return Ok(Receipt::Summarized);
                }
                self.perform_member(host).await
            }=>receipt,
        };
        Ready {
            work: self.work,
            result,
        }
    }
}

async fn deadline(at: Option<Instant>) {
    match at {
        Some(at) => sleep_until(at).await,
        None => pending().await,
    }
}

async fn timer(wait: Pause) -> Result<Receipt, Error> {
    let elapsed = async {
        let Some(ms) = wait.delay_ms else {
            return pending().await;
        };
        let duration = Duration::try_from_secs_f64(ms / 1000.0).map_err(|_| Error::host("invalid team timer"))?;
        sleep(duration).await;
        Ok::<_, Error>(())
    };
    if let Some(stop) = &wait.steering {
        tokio::select! {
            _=stop.cancelled()=>{},
            result=elapsed=>result?,
        }
    } else {
        elapsed.await?;
    }
    Ok(Receipt::Timer(wait))
}

impl Pending {
    pub(super) fn drain(
        member: Member,
        sender: Mail,
        stream: super::progress::Sink,
        delivery: Option<super::progress::RunDelivery>,
    ) -> Self {
        let token = Arc::new(());
        let notify = Notify(
            sender,
            Some(Notice {
                member,
                token: token.clone(),
            }),
        );
        let task = tokio::spawn(async move {
            let _notify = notify;
            stream.finish(delivery).await;
            Ready {
                work: Work::default(),
                result: Ok(Receipt::Observed),
            }
        });
        Self {
            token,
            task: Some(task),
        }
    }

    /// The terminal delivery only holds queued events and a completion sender.
    /// Leave its bounded reader alive after the member has been retired.
    pub(super) fn detach_delivery(mut self) {
        self.task.take();
    }

    pub(super) fn matches(&self, notice: &Notice) -> bool {
        Arc::ptr_eq(&self.token, &notice.token)
    }

    pub(super) async fn take(mut self) -> Result<Ready, Error> {
        let task = self.task.as_mut().ok_or_else(|| Error::host("no pending team work"))?;
        let ready = task.await.map_err(|err| Error::host(err.to_string()))?;
        self.task.take();
        Ok(ready)
    }

    pub(super) async fn stop(self, signal: &Cancel) -> Result<Work, Error> {
        signal.cancel("member stopped");
        self.take().await.map(|ready| ready.work)
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

pub(super) struct Activity {
    pub(super) observer: super::resident::TeamObserver,
    pub(super) stream: Option<super::progress::Sink>,
    pub(super) draining: Option<Box<State>>,
    pub(super) signals: Arc<Signals>,
    pub(super) expires: Option<Instant>,
    pub(super) permit: Option<Permit>,
    pub(super) pending: Option<Pending>,
    pub(super) work: Work,
}

impl Activity {
    pub(super) fn settle(mut self, state: &State, host: &Resources) {
        if let Some(Err(error)) = &state.result {
            self.signals.local.cancel(error.to_string());
        }
        if let Some(permit) = self.permit.take() {
            let status = run_status(state.result.as_ref());
            permit.finish_run(state.report.as_deref(), status, host.clock.as_ref());
        }
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        if self.pending.is_some() {
            self.signals.local.cancel("team dropped");
        }
    }
}
