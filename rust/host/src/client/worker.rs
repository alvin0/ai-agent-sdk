//! Dispatch Send inputs on a local Tokio host. Dropping a reply cancels the HTTP exchange.
use crate::{TokioHost, core::io::HostError};
use std::rc::Rc;
use tokio::{
    runtime::Builder,
    sync::{mpsc, oneshot},
    task::LocalSet,
};

pub(crate) trait Service: Send + 'static {
    type Input: Send + 'static;
    type Output: Send + 'static;

    async fn send(&self, host: &TokioHost, input: Self::Input) -> Self::Output;
}

struct Request<S: Service> {
    input: S::Input,
    reply: oneshot::Sender<S::Output>,
}

pub(crate) struct Worker<S: Service>(mpsc::Sender<Request<S>>);

impl<S: Service> Clone for Worker<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<S: Service> Worker<S> {
    pub(crate) fn new(name: &str, service: S) -> Result<Self, HostError> {
        let client = super::new()?;
        let failure = |error: std::io::Error| HostError::Network(error.to_string().into());
        let runtime = Builder::new_current_thread().enable_all().build().map_err(failure)?;
        let (jobs, pending) = mpsc::channel(1);
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let host = TokioHost::from_client(client);
                let tasks = LocalSet::new();
                tasks.block_on(&runtime, dispatch(Rc::new((service, host)), pending));
                runtime.block_on(tasks);
            })
            .map_err(failure)?;
        Ok(Self(jobs))
    }

    pub(crate) async fn send(&self, input: S::Input) -> Option<S::Output> {
        let (reply, response) = oneshot::channel();
        self.0.send(Request { input, reply }).await.ok()?;
        response.await.ok()
    }
}

async fn dispatch<S: Service>(worker: Rc<(S, TokioHost)>, mut pending: mpsc::Receiver<Request<S>>) {
    while let Some(Request { input, mut reply }) = pending.recv().await {
        let worker = worker.clone();
        tokio::task::spawn_local(async move {
            let (service, host) = worker.as_ref();
            tokio::select! {
                biased;
                ()=reply.closed()=>{},
                result=service.send(host,input)=>{let _returned=reply.send(result);}
            }
        });
    }
}
