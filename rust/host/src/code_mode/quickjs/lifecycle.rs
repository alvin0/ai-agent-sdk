//! A worker and its caller arbitrate final release once. No callback runs under the state lock.
use super::{QuickJsCodeExecutor, QuickJsWorkerEvent};
use std::{
    num::NonZeroUsize,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

static DETACHED: AtomicUsize = AtomicUsize::new(0);
static LIMIT: AtomicUsize = AtomicUsize::new(2);

impl QuickJsCodeExecutor {
    /// Additional time allowed for the worker to release its VM after interruption. 50 ms.
    pub const STOP_GRACE: Duration = Duration::from_millis(50);

    /// Number of interrupted VMs still running past the grace period, across all executors.
    pub fn detached_workers() -> usize {
        DETACHED.load(Ordering::SeqCst)
    }

    /// Set the process-wide refusal threshold. Defaults to two detached workers.
    /// Already admitted workers can finish or become detached even after the limit is reached.
    pub fn set_detached_worker_limit(limit: NonZeroUsize) {
        LIMIT.store(limit.get(), Ordering::SeqCst);
    }

    pub(super) fn at_limit() -> bool {
        Self::detached_workers() >= LIMIT.load(Ordering::SeqCst)
    }
}

enum Phase {
    Running,
    Detached(Option<mpsc::Receiver<()>>),
    Exited,
}

pub(super) struct Worker {
    pub(super) stop: Arc<AtomicBool>,
    pub(super) options: QuickJsCodeExecutor,
    phase: Mutex<Phase>,
}

impl Worker {
    pub(super) fn new(options: QuickJsCodeExecutor) -> Arc<Self> {
        Arc::new(Self {
            stop: Arc::default(),
            options,
            phase: Mutex::new(Phase::Running),
        })
    }
    fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn interrupt(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub(super) fn detach(&self) {
        let (tx, rx) = mpsc::channel();
        {
            let mut phase = self.phase();
            if !matches!(*phase, Phase::Running) {
                return;
            }
            DETACHED.fetch_add(1, Ordering::SeqCst);
            *phase = Phase::Detached(self.options.listener.is_some().then_some(rx));
        }
        if self.options.listener.is_some() {
            // An application callback must not hold the deadline hostage. The VM thread
            // orders Exited after this callback, even if it finishes during notification.
            let options = self.options.clone();
            let _notified = thread::Builder::new()
                .name("sdk-quickjs-observer".into())
                .spawn(move || {
                    options.observe(QuickJsWorkerEvent::Detached);
                    let _done = tx.send(());
                });
        }
    }

    pub(super) fn released(&self) {
        let previous = std::mem::replace(&mut *self.phase(), Phase::Exited);
        if let Phase::Detached(observer) = previous {
            DETACHED.fetch_sub(1, Ordering::SeqCst);
            if let Some(observer) = observer {
                let _done = observer.recv();
            }
        }
        self.options.observe(QuickJsWorkerEvent::Exited);
    }
}

/// The caller can also drop the entire future, including during the shutdown grace.
/// That path cannot await a timer or rely on the caller keeping Tokio alive.
pub(super) struct OnDrop(pub(super) Option<Arc<Worker>>);
impl Drop for OnDrop {
    fn drop(&mut self) {
        let Some(worker) = self.0.take() else { return };
        worker.interrupt();
        if !matches!(*worker.phase(), Phase::Running) {
            return;
        }
        let pending = worker.clone();
        let timer = thread::Builder::new().name("sdk-quickjs-stop".into()).spawn(move || {
            thread::sleep(QuickJsCodeExecutor::STOP_GRACE);
            pending.detach();
        });
        if timer.is_err() {
            worker.detach();
        }
    }
}
