//! Run provider plans against the selected file or application-owned credential source.
use super::{CredentialStore, LoginDocument, LoginError, LoginFile, LoginRecord};
use crate::{
    TokioHost,
    core::{
        composition::login::transactions::{Application, CommitTask, LoginPlan},
        run_engine::agent::Cancel,
    },
};
use std::borrow::Cow;
use tokio::runtime::Handle;

fn schedule(write: CommitTask) -> CommitTask {
    let Ok(runtime) = Handle::try_current() else {
        return Box::pin(async { Err(LoginError::host("Credential writes require a Tokio runtime")) });
    };
    let task = runtime.spawn(write);
    Box::pin(async move { task.await.map_err(|_| LoginError::host("Credential writer stopped"))? })
}

pub(super) enum Store<T> {
    File(LoginFile<T>),
    Custom(Application<T>),
}

pub(super) struct Operation<'a, T> {
    store: &'a Store<T>,
    signal: Cancel,
}

struct Wait(Option<Cancel>);

impl Drop for Wait {
    fn drop(&mut self) {
        if let Some(signal) = &self.0 {
            signal.cancel("login operation stopped");
        }
    }
}

impl<T: LoginDocument> Store<T> {
    pub(super) fn custom(store: impl CredentialStore<T>) -> Self {
        Self::Custom(Application::new(store, schedule))
    }

    pub(super) fn label(&self) -> Cow<'_, str> {
        match self {
            Self::File(file) => file.path().to_string_lossy(),
            Self::Custom(store) => Cow::Borrowed(store.label()),
        }
    }

    pub(super) fn operation(&self) -> Operation<'_, T> {
        Operation {
            store: self,
            signal: Cancel::new(),
        }
    }

    pub(super) async fn read(&self) -> Result<Option<LoginRecord<T>>, LoginError> {
        self.operation().read().await
    }

    pub(super) async fn commit(&self, value: &T, expected: Option<&str>) -> Result<String, LoginError> {
        self.operation().commit(value, expected).await
    }
}

impl<T: LoginDocument> Operation<'_, T> {
    async fn wait<R>(&self, task: impl Future<Output = R>) -> R {
        let mut guard = Wait(Some(self.signal.clone()));
        let result = task.await;
        guard.0 = None;
        result
    }

    pub(super) async fn read(&self) -> Result<Option<LoginRecord<T>>, LoginError> {
        match self.store {
            Store::File(file) => file.read().await,
            Store::Custom(store) => self.wait(store.read(self.signal.clone())).await,
        }
    }

    pub(super) async fn commit(&self, value: &T, expected: Option<&str>) -> Result<String, LoginError> {
        match self.store {
            Store::File(file) => file.commit(value, expected).await,
            Store::Custom(store) => self.wait(store.commit(value, expected, self.signal.clone())).await,
        }
    }

    pub(super) async fn perform<R: Send + 'static>(
        &self,
        task: impl FnOnce(&LoginPlan<T>, &TokioHost, Handle) -> Result<R, LoginError> + Send + 'static,
    ) -> Result<R, LoginError> {
        let plan = match self.store {
            Store::File(file) => LoginPlan::File(file.plan()?),
            Store::Custom(store) => LoginPlan::Custom(store.clone(), self.signal.clone()),
        };
        self.wait(super::blocking(move |host, handle| task(&plan, host, handle)))
            .await
    }
}
