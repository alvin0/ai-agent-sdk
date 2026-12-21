//! Turn-scoped retention policy for finalized nested tool values.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    EntryTooLarge,
    StoreFull,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Self::EntryTooLarge => "entry-too-large",
            Self::StoreFull => "store-full",
        }
    }
}

pub fn admit(
    (bytes, entry_limit): (f64, f64),
    (entries, entry_count_limit): (f64, f64),
    (total, total_limit): (f64, f64),
) -> Result<(), Refusal> {
    if bytes > entry_limit {
        return Err(Refusal::EntryTooLarge);
    }
    if entries >= entry_count_limit || total + bytes > total_limit {
        return Err(Refusal::StoreFull);
    }
    Ok(())
}

pub fn expired(now: f64, expires_at: f64) -> bool {
    now >= expires_at
}
