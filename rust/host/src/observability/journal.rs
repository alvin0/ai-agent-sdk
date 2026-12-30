//! Durable observation batches on the runtime-delivery JSONL journal.
use super::{DeliveryError, ExportAck, ObservationDeliveryBatch, ObservationExporter};
pub use crate::core::observability::companion::runtime_journal::export::{
    JournalItem, JournalOptions, JournalRecord, JournalRecovery,
};
use crate::{
    TokioHost,
    core::{
        io::{AbortController, AbortSignal, Host},
        observability::companion::runtime_journal::Journal,
    },
    node::journal_runtime::recovery,
};
use serde_json::Value;
use std::{path::Path, sync::Arc};
use tokio::sync::{Mutex, mpsc, oneshot};

type Result<T> = std::result::Result<T, DeliveryError>;
type Reply<T> = oneshot::Sender<Result<T>>;

enum Command {
    Batch(Box<ObservationDeliveryBatch>, Reply<ExportAck>),
    Flush(Reply<()>),
    Shutdown(Reply<()>),
}

/// A bounded serial writer. Clones share the same journal and close together.
#[derive(Clone)]
pub struct JsonlObservationExporter {
    commands: mpsc::Sender<Command>,
    closed: Arc<Mutex<bool>>,
}

fn stopped() -> DeliveryError {
    DeliveryError::new("runtime observation journal is closed")
}

impl JsonlObservationExporter {
    /// Prepare the root, load the cursor, repair recoverable tails and open a new segment.
    pub async fn open(options: JournalOptions) -> Result<Self> {
        let (commands, receiver) = mpsc::channel(1);
        let (ready, started) = oneshot::channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| DeliveryError::new(error.to_string()))?;
        std::thread::Builder::new()
            .name("runtime-journal".into())
            .spawn(move || {
                runtime.block_on(serve(options, receiver, ready));
            })
            .map_err(|error| DeliveryError::new(error.to_string()))?;
        started.await.map_err(|_| stopped())??;
        Ok(Self {
            commands,
            closed: Arc::default(),
        })
    }

    async fn submit<T>(&self, command: impl FnOnce(Reply<T>) -> Command) -> Result<T> {
        let slot = self.commands.reserve().await.map_err(|_| stopped())?;
        let (tx, rx) = oneshot::channel();
        slot.send(command(tx));
        rx.await.map_err(|_| stopped())?
    }
}

impl ObservationExporter for JsonlObservationExporter {
    async fn export(&self, batch: &ObservationDeliveryBatch) -> Result<ExportAck> {
        self.submit(|reply| Command::Batch(Box::new(batch.clone()), reply))
            .await
    }
    async fn flush(&self) -> Result<()> {
        self.submit(Command::Flush).await
    }
    async fn shutdown(&self) -> Result<()> {
        let mut closed = self.closed.lock().await;
        if *closed {
            return Ok(());
        }
        self.submit(Command::Shutdown).await?;
        *closed = true;
        Ok(())
    }
}

async fn start(options: JournalOptions, signal: &AbortSignal) -> Result<(Journal, TokioHost)> {
    let host = TokioHost::new()?;
    let journal = options.writer()?;
    journal.run(("ready", &Value::Null), &host, signal).await?;
    Ok((journal, host))
}

async fn serve(options: JournalOptions, mut receiver: mpsc::Receiver<Command>, ready: Reply<()>) {
    let signal = AbortController::new().signal();
    let (mut journal, host) = match start(options, &signal).await {
        Ok(pair) => pair,
        Err(error) => {
            let _sent = ready.send(Err(error));
            return;
        }
    };
    let _ready = ready.send(Ok(()));
    while let Some(command) = receiver.recv().await {
        match command {
            Command::Batch(batch, reply) => {
                let result = journal.deliver(&batch, (&host, &signal), &mut recovery::effect).await;
                let _sent = reply.send(result);
            }
            Command::Flush(reply) => {
                let result = journal.run(("sync", &Value::Null), &host, &signal).await;
                let _sent = reply.send(result.map(|_| ()).map_err(DeliveryError::from));
            }
            Command::Shutdown(reply) => {
                let _sent = reply.send(journal.shutdown(&host, &signal).await);
                return;
            }
        }
    }
    let _closed = journal.shutdown(&host, &signal).await;
}

/// Recover a closed journal in the supplied parent directory. Repairs torn tails
/// and quarantines corrupt final frames. Mid-file corruption is fatal.
pub async fn recover_runtime_observation_journal(root: impl AsRef<Path>) -> Result<JournalRecovery> {
    let root = serde_json::to_value(root.as_ref())?;
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        runtime.block_on(async move {
            let host = TokioHost::new()?;
            let signal = AbortController::new().signal();
            let parent = host.call("runtimeJournal.root", root, &signal).await?;
            let dir = host.call("runtimeJournal.directory", parent, &signal).await?;
            let path = dir
                .as_str()
                .ok_or_else(|| DeliveryError::new("invalid runtime journal path"))?;
            let plan = recovery::report(&host, Path::new(path), &signal).await?;
            Ok(serde_json::from_value(plan)?)
        })
    })
    .await
    .map_err(|_| stopped())?
}
