//! Visit literals in grant order. Build the source index on demand, in catalog order.
use std::{collections::HashMap, hash::Hash};

pub(crate) enum Target<N, S> {
    Tool(N),
    Source(S),
}

pub(crate) trait Catalog {
    type Name;
    type Tool: Clone;
    type Source: Eq + Hash;
    type Error;

    fn lookup(&self, name: &Self::Name) -> Result<Option<Self::Tool>, Self::Error>;
    fn name(&self, tool: &Self::Tool) -> Result<Self::Name, Self::Error>;
    fn source(&self, tool: &Self::Tool) -> Result<Option<Self::Source>, Self::Error>;
    fn each(&self, visit: impl FnMut(Self::Tool) -> Result<(), Self::Error>) -> Result<(), Self::Error>;

    fn groups(&self) -> Result<Groups<Self::Source, Self::Tool>, Self::Error> {
        let mut groups = HashMap::new();
        self.each(|tool| {
            if let Some(key) = self.source(&tool)? {
                groups.entry(key).or_insert_with(Vec::new).push(tool);
            }
            Ok(())
        })?;
        Ok(Groups(groups))
    }
}

pub(crate) struct Groups<S, T>(HashMap<S, Vec<T>>);

pub(crate) struct Expansion<C: Catalog> {
    catalog: C,
    sources: Option<Groups<C::Source, C::Tool>>,
}

impl<C: Catalog> Expansion<C> {
    pub(crate) fn new(catalog: C) -> Self {
        Self { catalog, sources: None }
    }

    pub(crate) fn expand(
        &mut self,
        target: Target<C::Name, impl FnOnce() -> Result<C::Source, C::Error>>,
        mut visit: impl FnMut(C::Name, Option<C::Tool>) -> Result<(), C::Error>,
    ) -> Result<(), C::Error> {
        match target {
            Target::Tool(name) => {
                let value = self.catalog.lookup(&name)?;
                visit(name, value)
            }
            Target::Source(key) => {
                if self.sources.is_none() {
                    self.sources = Some(self.catalog.groups()?);
                }
                let Some(groups) = &self.sources else { return Ok(()) };
                for entry in groups.0.get(&key()?).into_iter().flatten() {
                    visit(self.catalog.name(entry)?, Some(entry.clone()))?;
                }
                Ok(())
            }
        }
    }
}

pub(crate) fn contains<E>(
    named: bool,
    source: impl FnOnce() -> Result<Option<bool>, E>,
    generated: impl FnOnce() -> Result<bool, E>,
) -> Result<bool, E> {
    if named {
        return Ok(true);
    }
    match source()? {
        None => Ok(false),
        Some(explicit) => Ok(super::source_selects(explicit, !explicit && generated()?)),
    }
}

pub(crate) fn hidden<T>(inherited: Option<T>, current: impl FnOnce() -> T) -> T {
    inherited.unwrap_or_else(current)
}

/// Context resolution only needs a program that can render a section.
/// Dispatch needs the implementation even without a renderer.
pub(crate) fn read<T, E>(
    tool: Option<T>,
    context: bool,
    renderer: impl FnOnce(&T) -> Result<bool, E>,
) -> Result<Option<T>, E> {
    match tool {
        Some(tool) if !context || renderer(&tool)? => Ok(Some(tool)),
        _ => Ok(None),
    }
}
