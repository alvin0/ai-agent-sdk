use super::{Config, Fault, Item, Kind, Memory, OBJECTIVE, text_units};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct Restored {
    version: u8,
    items: Vec<RestoredItem>,
    #[serde(default)]
    explicit_original_objective: bool,
}

use crate::team::journal::RestoredItem;

impl crate::run_engine::agent::MemorySnapshot {
    /// Version of this snapshot. Newly saved task memory has version one.
    pub const fn version(&self) -> u8 {
        self.0.version
    }

    /// Whether the application supplied the original objective explicitly.
    /// Automatic objectives can be rewritten and default to false.
    pub const fn explicit_original_objective(&self) -> bool {
        self.0.explicit_original_objective
    }

    /// Retained items in insertion order. A new unseeded snapshot is empty.
    pub fn items(&self) -> impl ExactSizeIterator<Item = super::AgentMemoryItem> + '_ {
        self.0.items.iter().cloned().map(|row| row.into_item(0))
    }

    pub(crate) fn journal(items: Vec<RestoredItem>) -> Self {
        Self(Restored {
            version: super::SNAPSHOT_VERSION,
            items,
            explicit_original_objective: false,
        })
    }

    pub(crate) fn into_journal(self) -> Option<Vec<RestoredItem>> {
        (self.0.version == super::SNAPSHOT_VERSION && !self.0.explicit_original_objective).then_some(self.0.items)
    }

    // The application store omits an unset objective. Session checkpoints retain it.
    pub(in crate::run_engine) fn write<S: serde::Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct View<'a> {
            version: u8,
            items: &'a [RestoredItem],
            #[serde(skip_serializing_if = "std::ops::Not::not")]
            explicit_original_objective: bool,
        }
        View {
            version: self.0.version,
            items: &self.0.items,
            explicit_original_objective: self.0.explicit_original_objective,
        }
        .serialize(out)
    }
}

impl Memory {
    pub(in crate::run_engine) fn install_persisted(&mut self, snapshot: Restored, stamp: &str) -> Result<(), Fault> {
        *self = Self::restore(self.config.clone(), snapshot, stamp)?;
        Ok(())
    }

    pub(in crate::run_engine) fn persistence_items(&self) -> usize {
        usize::try_from(self.config.max_items.min(1_024)).unwrap_or(1_024)
    }

    pub(in crate::run_engine) fn restore(mut config: Config, snapshot: Restored, stamp: &str) -> Result<Self, Fault> {
        if snapshot.version != super::SNAPSHOT_VERSION {
            return Err(Fault::InvalidMemory);
        }
        config.seed.clear();
        let mut memory = Self::new(config, stamp)?;
        for row in snapshot.items {
            memory.add_restored(row)?;
        }
        if snapshot.explicit_original_objective && !memory.rows.get(OBJECTIVE).is_some_and(declares_objective) {
            return Err(Fault::InvalidMemory);
        }
        memory.explicit_objective = snapshot.explicit_original_objective;
        Ok(memory)
    }

    fn add_restored(&mut self, row: RestoredItem) -> Result<(), Fault> {
        use crate::accounting::terminal::format::timestamp;
        use crate::memory::records::validation::{valid_content, valid_id};
        if !valid_id(&row.id)
            || !valid_content(&row.content)
            || !timestamp(&row.created_at)
            || !timestamp(&row.updated_at)
            || self.rows.contains_key(&row.id)
        {
            return Err(Fault::InvalidMemory);
        }
        let width = f64::from(text_units(&row.content)?);
        let position = self.next_position;
        self.next_position = position.checked_add(1).ok_or(Fault::IdExhausted)?;
        self.capacity
            .restore(-1.0, width, &row.id)
            .map_err(|_| Fault::InvalidMemory)?;
        self.rows.insert(row.id.clone(), row.into_item(position));
        Ok(())
    }
}

fn declares_objective(item: &Item) -> bool {
    let Ok(yes) = crate::memory::records::prompt::declares_objective(Some(&item.id), || {
        Ok::<_, std::convert::Infallible>(item.kind == Kind::Objective)
    });
    yes
}

impl RestoredItem {
    fn into_item(self, position: u32) -> Item {
        Item {
            id: self.id,
            kind: self.kind,
            content: self.content,
            created_at: self.created_at,
            updated_at: self.updated_at,
            position,
        }
    }
}

impl From<super::Snapshot<'_>> for Restored {
    fn from(snapshot: super::Snapshot<'_>) -> Self {
        let items = snapshot
            .items
            .into_iter()
            .map(|item| RestoredItem {
                id: item.id.clone(),
                kind: item.kind,
                content: item.content.clone(),
                created_at: item.created_at.clone(),
                updated_at: item.updated_at.clone(),
            })
            .collect();
        Self {
            version: snapshot.version,
            items,
            explicit_original_objective: snapshot.explicit_original_objective,
        }
    }
}
