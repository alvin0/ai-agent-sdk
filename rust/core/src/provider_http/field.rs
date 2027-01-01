//! Per-adapter optional field negotiation shared by HTTP model streams.
use crate::run_engine::agent::{Chunk, Error, InputModality, Model, ModelRequest, ModelStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Primary,
    Fallback,
}

pub(crate) enum Recovery {
    Propagate,
    Disable,
}

impl Route {
    pub(crate) fn select(disabled: bool) -> Self {
        if disabled { Self::Fallback } else { Self::Primary }
    }

    // Consult the route actually dispatched. A concurrent rejection can only
    // change the initial selection for future pulls.
    pub(crate) fn recover<E>(self, classify: impl FnOnce() -> Result<bool, E>) -> Result<Recovery, E> {
        Ok(match self {
            Self::Primary if classify()? => Recovery::Disable,
            Self::Primary | Self::Fallback => Recovery::Propagate,
        })
    }
}

/// Retry dispatch failures caused by an optional field without sending that field.
///
/// The first poll chooses the route. Once a primary rejection is recognized, all
/// clones skip the primary on subsequent calls. Primary metadata stays in effect.
/// An already started primary can still retry once, even after yielding chunks.
#[derive(Clone)]
pub struct FieldFallbackAdapter(Arc<Routes>);

struct Routes {
    primary: Box<dyn Model>,
    fallback: Box<dyn Model>,
    classify: Box<dyn Fn(&Error) -> bool + Send + Sync>,
    disabled: AtomicBool,
}

impl FieldFallbackAdapter {
    /// Start with the field enabled. Only a primary error reaches `is_field_rejection`.
    pub fn new(
        with_field: impl Model + 'static,
        without_field: impl Model + 'static,
        is_field_rejection: impl Fn(&Error) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Routes {
            primary: Box::new(with_field),
            fallback: Box::new(without_field),
            classify: Box::new(is_field_rejection),
            disabled: AtomicBool::new(false),
        }))
    }

    /// Whether a recognized rejection has disabled the field. Initially false.
    #[must_use]
    pub fn disabled(&self) -> bool {
        self.0.disabled.load(Ordering::Acquire)
    }
}

impl Model for FieldFallbackAdapter {
    fn input_modalities(&self, model: &str) -> Option<&[InputModality]> {
        self.0.primary.input_modalities(model)
    }

    fn stream(&self, request: ModelRequest) -> ModelStream {
        let adapter = self.clone();
        ModelStream::new(futures_util::stream::unfold(Pull::Pending(request), move |pull| {
            let owner = adapter.clone();
            async move { owner.next(pull).await }
        }))
    }
}

enum Pull {
    Pending(ModelRequest),
    Reading {
        route: Route,
        stream: ModelStream,
        request: Option<ModelRequest>,
    },
    Done,
}

impl FieldFallbackAdapter {
    fn start(&self, request: ModelRequest) -> Pull {
        match Route::select(self.disabled()) {
            Route::Primary => Pull::Reading {
                route: Route::Primary,
                stream: self.0.primary.stream(request.clone()),
                request: Some(request),
            },
            Route::Fallback => self.fallback(request),
        }
    }

    fn fallback(&self, request: ModelRequest) -> Pull {
        Pull::Reading {
            route: Route::Fallback,
            stream: self.0.fallback.stream(request),
            request: None,
        }
    }

    async fn next(&self, mut pull: Pull) -> Option<(Result<Chunk, Error>, Pull)> {
        loop {
            let (route, mut stream, request) = match pull {
                Pull::Done => return None,
                Pull::Pending(request) => {
                    pull = self.start(request);
                    continue;
                }
                Pull::Reading { route, stream, request } => (route, stream, request),
            };
            let error = match stream.next().await? {
                Ok(chunk) => return Some((Ok(chunk), Pull::Reading { route, stream, request })),
                Err(error) => error,
            };
            drop(stream);
            let Ok(decision) = route.recover(|| Ok::<_, std::convert::Infallible>((self.0.classify)(&error)));
            let Recovery::Disable = decision else {
                return Some((Err(error), Pull::Done));
            };
            self.0.disabled.store(true, Ordering::Release);
            pull = self.fallback(request?);
        }
    }
}
