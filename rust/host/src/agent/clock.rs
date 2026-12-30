use crate::{Clock, Error, Moment, Random};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

pub(crate) struct System(Instant);

impl Default for System {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for System {
    fn now(&self) -> Moment {
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        Moment {
            at: utc(epoch),
            elapsed_ms: self.0.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

// Convert days since the Unix epoch to Gregorian years, starting in March.
// Each 400-year cycle has 146097 days and ends in a leap year.
fn utc(epoch: Duration) -> String {
    let seconds = epoch.as_secs();
    let days = seconds / 86400 + 719468;
    let cycle = days / 146097;
    let day = days % 146097;
    let year = (day - day / 1460 + day / 36524 - day / 146096) / 365;
    let offset = day - (365 * year + year / 4 - year / 100);
    let month = (5 * offset + 2) / 153;
    let date = offset - (153 * month + 2) / 5 + 1;
    let year = 400 * cycle + year + u64::from(month >= 10);
    let month = (month + 2) % 12 + 1;
    let (hour, minute, second) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    let millis = epoch.subsec_millis();
    format!("{year:04}-{month:02}-{date:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

pub(super) struct Entropy;

impl Random for Entropy {
    fn fill(&self, bytes: &mut [u8]) -> Result<(), Error> {
        getrandom::fill(bytes).map_err(|error| Error::host(error.to_string()))
    }
}

pub(super) fn random_identity<const N: usize>(random: &dyn Random) -> Result<String, Error> {
    let mut bytes = [0; N];
    random.fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl super::Resources {
    pub(super) fn identity<const N: usize>(&self) -> Result<String, Error> {
        random_identity::<N>(self.random.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(utc(Duration::ZERO), "1970-01-01T00:00:00.000Z");
        assert_eq!(utc(Duration::from_secs(951782400)), "2000-02-29T00:00:00.000Z");
    }
}
