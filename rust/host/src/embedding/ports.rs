//! Default samples for embedding when the application did not supply its own ports.
use crate::{Clock, Error, Moment, Random};
use tokio::time::Instant;

pub(super) struct Elapsed(pub Instant);

impl Clock for Elapsed {
    fn now(&self) -> Moment {
        // The embedding machine only needs the monotonic component.
        Moment {
            at: String::new(),
            elapsed_ms: self.0.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

pub(super) struct Entropy;

impl Random for Entropy {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), Error> {
        getrandom::fill(bytes).map_err(|error| Error::host(error.to_string()))
    }
}
