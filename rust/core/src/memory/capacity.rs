use std::fmt;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryCapacityError {
    Duplicate,
    ItemTooLarge,
    TooManyItems,
    TooManyCharacters,
}

impl fmt::Display for MemoryCapacityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Duplicate => "memory ID already exists",
            Self::ItemTooLarge => "memory item exceeds its character limit",
            Self::TooManyItems => "memory has reached its item limit",
            Self::TooManyCharacters => "memory has reached its character limit",
        };
        formatter.write_str(message)
    }
}

impl std::error::Error for MemoryCapacityError {}

impl MemoryCapacityError {
    /// The host ABI otherwise returns the proposed nonnegative character count.
    pub fn code(self) -> f64 {
        match self {
            Self::Duplicate => -1.0,
            Self::ItemTooLarge => -2.0,
            Self::TooManyItems => -3.0,
            Self::TooManyCharacters => -4.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidMemoryCapacity;

impl fmt::Display for InvalidMemoryCapacity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid memory capacity state")
    }
}

impl std::error::Error for InvalidMemoryCapacity {}

/// IDs issued by the host render as `memory-{number}`. The state reads only reserved ASCII IDs,
/// while the host retains the original identifier.
#[derive(Debug, Clone, Copy)]
pub enum MemoryId<'a> {
    Explicit(&'a str),
    Generated(f64),
}

/// Tracks durable memory limits, UTF-16 content lengths, and generated IDs.
///
/// The host stores the items and supplies the prior length so application objects and their
/// identity stay on the host. A capacity check is read-only until the host commits the item.
#[derive(Debug)]
pub struct MemoryCapacity {
    max_items: f64,
    max_item_chars: f64,
    max_stored_chars: f64,
    next_id: f64,
    items: f64,
    stored_chars: f64,
}

impl MemoryCapacity {
    pub fn new(max_items: f64, max_item_chars: f64, max_stored_chars: f64) -> Result<Self, InvalidMemoryCapacity> {
        if ![max_items, max_item_chars, max_stored_chars]
            .into_iter()
            .all(|value| is_safe_count(value) && value > 0.0)
            || max_item_chars > max_stored_chars
        {
            return Err(InvalidMemoryCapacity);
        }
        Ok(Self {
            max_items,
            max_item_chars,
            max_stored_chars,
            next_id: 1.0,
            items: 0.0,
            stored_chars: 0.0,
        })
    }

    pub fn state(&self) -> [f64; 3] {
        [self.next_id, self.items, self.stored_chars]
    }

    pub fn restore_state(&mut self, state: &[f64]) -> Result<(), InvalidMemoryCapacity> {
        let [next_id, items, stored_chars] = *state else {
            return Err(InvalidMemoryCapacity);
        };
        if !is_safe_count(next_id)
            || next_id < 1.0
            || !is_safe_count(items)
            || items > self.max_items
            || !is_safe_count(stored_chars)
            || stored_chars > self.max_stored_chars
        {
            return Err(InvalidMemoryCapacity);
        }
        self.next_id = next_id;
        self.items = items;
        self.stored_chars = stored_chars;
        Ok(())
    }

    pub fn next_id(&self) -> f64 {
        self.next_id
    }

    /// Provide a negative prior length when the ID is absent.
    pub fn check(&self, existing_chars: f64, chars: f64, restoring: bool) -> Result<f64, MemoryCapacityError> {
        let existing = existing_chars >= 0.0;
        if restoring && existing {
            return Err(MemoryCapacityError::Duplicate);
        }
        if !is_safe_count(chars) || chars > self.max_item_chars {
            return Err(MemoryCapacityError::ItemTooLarge);
        }
        if !existing && self.items >= self.max_items {
            return Err(MemoryCapacityError::TooManyItems);
        }
        let next = self.stored_chars - existing_chars.max(0.0) + chars;
        if !is_safe_count(next) || next > self.max_stored_chars {
            return Err(MemoryCapacityError::TooManyCharacters);
        }
        Ok(next)
    }

    pub fn commit(
        &mut self,
        existing: bool,
        resulting_chars: f64,
        id: MemoryId<'_>,
    ) -> Result<f64, InvalidMemoryCapacity> {
        if !is_safe_count(resulting_chars)
            || resulting_chars > self.max_stored_chars
            || (!existing && self.items >= self.max_items)
        {
            return Err(InvalidMemoryCapacity);
        }
        let successor = match id {
            MemoryId::Explicit(id) => id_successor(id),
            MemoryId::Generated(id) if is_safe_count(id) && id >= 1.0 => (id < MAX_SAFE_INTEGER).then_some(id + 1.0),
            MemoryId::Generated(_) => return Err(InvalidMemoryCapacity),
        };
        Ok(self.commit_checked(existing, resulting_chars, successor))
    }

    pub fn restore(&mut self, existing_chars: f64, chars: f64, id: &str) -> Result<f64, MemoryCapacityError> {
        let resulting_chars = self.check(existing_chars, chars, true)?;
        Ok(self.commit_checked(false, resulting_chars, id_successor(id)))
    }

    fn commit_checked(&mut self, existing: bool, resulting_chars: f64, successor: Option<f64>) -> f64 {
        if !existing {
            self.items += 1.0;
        }
        self.stored_chars = resulting_chars;
        if let Some(successor) = successor {
            self.next_id = self.next_id.max(successor);
        }
        self.next_id
    }

    pub fn forget(&mut self, chars: f64) -> Result<(), InvalidMemoryCapacity> {
        if self.items < 1.0 || !is_safe_count(chars) || chars > self.stored_chars {
            return Err(InvalidMemoryCapacity);
        }
        self.items -= 1.0;
        self.stored_chars -= chars;
        Ok(())
    }
}

fn is_safe_count(value: f64) -> bool {
    (0.0..=MAX_SAFE_INTEGER).contains(&value) && value.fract() == 0.0
}

pub(super) fn id_successor(id: &str) -> Option<f64> {
    let suffix = id.strip_prefix("memory-")?;
    let mut value = 0.0;
    for byte in suffix.bytes() {
        if !byte.is_ascii_digit() {
            return None;
        }
        value = value * 10.0 + f64::from(byte - b'0');
        if value >= MAX_SAFE_INTEGER {
            return None;
        }
    }
    (value >= 1.0).then_some(value + 1.0)
}

#[cfg(test)]
mod tests {
    use super::{InvalidMemoryCapacity, MemoryCapacity, MemoryCapacityError, MemoryId};

    #[test]
    fn capacity_is_transactional_and_resume_reserves_ids() -> Result<(), InvalidMemoryCapacity> {
        let mut capacity = MemoryCapacity::new(2.0, 5.0, 7.0)?;
        assert_eq!(capacity.check(-1.0, 6.0, false), Err(MemoryCapacityError::ItemTooLarge));
        assert_eq!(capacity.next_id(), 1.0);
        let id = "memory-0017";
        assert_eq!(capacity.check(-1.0, 4.0, true), Ok(4.0));
        assert_eq!(capacity.restore(-1.0, 4.0, id), Ok(18.0));
        assert_eq!(capacity.next_id(), 18.0);
        assert_eq!(capacity.check(4.0, 3.0, true), Err(MemoryCapacityError::Duplicate));
        assert_eq!(capacity.check(4.0, 3.0, false), Ok(3.0));
        capacity.commit(true, 3.0, MemoryId::Explicit(id))?;
        assert_eq!(
            capacity.check(-1.0, 5.0, false),
            Err(MemoryCapacityError::TooManyCharacters)
        );
        capacity.commit(false, 4.0, MemoryId::Explicit("x"))?;
        assert_eq!(capacity.check(-1.0, 1.0, false), Err(MemoryCapacityError::TooManyItems));
        capacity.forget(3.0)?;
        assert_eq!(capacity.check(-1.0, 5.0, false), Ok(6.0));
        assert_eq!(capacity.next_id(), 18.0);
        assert_eq!(capacity.commit(false, 6.0, MemoryId::Generated(18.0))?, 19.0);
        Ok(())
    }
}
