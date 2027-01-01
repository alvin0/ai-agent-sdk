//! Validate seeds in read order, before either host creates a task memory.
use super::{HashSet, id_successor};

pub(crate) struct Budget {
    limits: [f64; 3],
    ids: HashSet<String>,
    next: f64,
    chars: f64,
}

pub(crate) enum Rejection {
    Duplicate(String),
    Limit(String),
}

impl Rejection {
    pub(crate) fn message(self) -> String {
        match self {
            Self::Duplicate(message) | Self::Limit(message) => message,
        }
    }
}

impl Budget {
    pub(crate) fn new(limits: [f64; 3]) -> Self {
        Self {
            limits,
            ids: HashSet::new(),
            next: 1.0,
            chars: 0.0,
        }
    }

    pub(crate) fn reserve(&mut self, explicit: Option<&str>) -> Result<String, Rejection> {
        let id = explicit.map_or_else(
            || {
                let id = format!("memory-{}", self.next);
                self.next += 1.0;
                id
            },
            str::to_owned,
        );
        if let Some(successor) = id_successor(&id) {
            self.next = self.next.max(successor);
        }
        if !self.ids.insert(id.clone()) {
            return Err(Rejection::Duplicate(format!("duplicate agent memory seed id '{id}'")));
        }
        Ok(id)
    }

    pub(crate) fn add(&mut self, id: &str, chars: f64) -> Result<(), Rejection> {
        let [_, item, total] = self.limits;
        if chars > item {
            return Err(Rejection::Limit(format!(
                "agent memory seed '{id}' exceeds the {item}-character limit"
            )));
        }
        self.chars += chars;
        if self.chars > total {
            return Err(Rejection::Limit(format!(
                "agent memory seed exceeds the {total}-character limit"
            )));
        }
        Ok(())
    }

    pub(crate) fn finish(&self) -> Result<(), Rejection> {
        let [items, _, _] = self.limits;
        if f64::from(u32::try_from(self.ids.len()).unwrap_or(u32::MAX)) > items {
            return Err(Rejection::Limit(format!(
                "agent memory seed exceeds the {items}-item limit"
            )));
        }
        Ok(())
    }
}
