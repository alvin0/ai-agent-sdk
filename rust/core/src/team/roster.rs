use serde_json::{Value, json};

struct Member {
    name: String,
    slot: u32,
    lead: bool,
    released: bool,
}

/// Team roster metadata. Hosts retain session and transport objects by opaque slot.
pub struct Roster {
    id: String,
    limit: f64,
    last_slot: u32,
    locals: Vec<Member>,
    remotes: Vec<Member>,
    managed: Option<Box<super::managed_state::ManagedState>>,
}

impl Roster {
    pub(crate) fn member_name<T, E>(given: Option<T>, fallback: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
        given.map_or_else(fallback, Ok)
    }

    /// Allocate a roster for one team with an explicit member capacity.
    pub fn new(id: String, limit: f64) -> Self {
        Self {
            id,
            limit,
            last_slot: 0,
            locals: Vec::new(),
            remotes: Vec::new(),
            managed: None,
        }
    }

    pub(crate) fn next_slot(&mut self) -> Result<u32, &'static str> {
        self.last_slot = self.last_slot.checked_add(1).ok_or("Invalid team roster slot")?;
        Ok(self.last_slot)
    }

    /// Dispatch a binding command. Native composition uses the typed operations directly.
    pub fn apply(&mut self, command: &str) -> serde_json::Result<String> {
        let input = serde_json::from_str::<Value>(command)?;
        let result = match self.command(&input) {
            Ok(value) => json!({ "value": value }),
            Err(error) => json!({ "error": error }),
        };
        serde_json::to_string(&result)
    }

    pub(crate) fn command(&mut self, input: &Value) -> Result<Value, String> {
        let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
        let local = input.get("local").and_then(Value::as_bool).unwrap_or_default();
        let slot = input
            .get("slot")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok());
        let result = match input.get("op").and_then(Value::as_str) {
            Some(op) if op.starts_with("managed") => self.managed.get_or_insert_with(Box::default).apply(op, input)?,
            Some("admit") => {
                self.admit(name)?;
                Value::Null
            }
            Some("defaultRole") => json!(self.default_role()),
            Some("lead") => {
                self.admit_lead()?;
                Value::Null
            }
            Some("lookup") => json!(self.lookup(name, local)),
            Some("slots") => json!(self.slots(local).collect::<Vec<_>>()),
            Some("clear") => {
                self.clear();
                Value::Null
            }
            Some("insert") => {
                let slot = slot.ok_or_else(|| "Invalid team roster slot".to_owned())?;
                let lead = input.get("lead").and_then(Value::as_bool).unwrap_or_default();
                json!(self.insert(name.to_owned(), (local, lead), slot))
            }
            Some("remove") => json!(self.remove(name, local, slot)),
            Some("release") => json!(self.set_reservation(name, true)?),
            Some("reserve") => json!(self.set_reservation(name, false)?),
            _ => return Err("Unknown team roster operation".into()),
        };
        Ok(result)
    }

    pub(crate) fn admit(&self, name: &str) -> Result<(), String> {
        if self
            .locals
            .iter()
            .chain(&self.remotes)
            .any(|member| member.name == name)
        {
            return Err(format!("A2A member '{name}' is already attached or linked"));
        }
        self.capacity()
    }

    /// Resolve a local member after checking address availability. Without a role only the first local leads.
    pub fn local_role(&self, requested: Option<bool>) -> Result<bool, String> {
        let lead = requested.unwrap_or_else(|| self.default_role() == "lead");
        if lead {
            self.admit_lead()?;
        }
        Ok(lead)
    }

    /// A local session cannot be removed while either its run or a pending wake is alive.
    /// Read wake state lazily because the application may be computing it on demand.
    pub fn can_detach<E>(running: bool, waking: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
        Ok(!running && !waking()?)
    }

    /// Prefix of the public error for an active local session.
    pub const BUSY: &'static str = "cannot detach running A2A member '";

    /// Resolve a local session first, then a transport when allowed. Errors retain the exact caller address.
    pub fn require(&self, name: &str, local: bool) -> Result<u32, &'static str> {
        if let Some(slot) = self.lookup(name, true) {
            return Ok(slot);
        }
        if local {
            return Err("unknown local A2A member '");
        }
        self.lookup(name, false).ok_or("unknown A2A member '")
    }

    pub(crate) fn default_role(&self) -> &'static str {
        if self.locals.is_empty() { "lead" } else { "peer" }
    }

    pub(crate) fn admit_lead(&self) -> Result<(), String> {
        let Ok(conflict) = Self::lead_conflict(
            self.locals
                .iter()
                .map(|member| Ok::<_, std::convert::Infallible>(member.lead)),
        );
        if conflict {
            return Err(Self::duplicate_lead(&self.id));
        }
        Ok(())
    }

    /// Check only through the first lead. Never inspect later roles after a conflict.
    pub(crate) fn lead_conflict<E>(members: impl Iterator<Item = Result<bool, E>>) -> Result<bool, E> {
        for member in members {
            if member? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn duplicate_lead(id: &str) -> String {
        format!("A2A team '{id}' already has a lead")
    }

    fn members(&self, local: bool) -> &[Member] {
        if local { &self.locals } else { &self.remotes }
    }

    pub(crate) fn lookup(&self, name: &str, local: bool) -> Option<u32> {
        self.members(local)
            .iter()
            .find(|member| member.name == name)
            .map(|member| member.slot)
    }

    pub(crate) fn slots(&self, local: bool) -> impl Iterator<Item = u32> + '_ {
        self.members(local).iter().map(|member| member.slot)
    }

    pub(crate) fn clear(&mut self) {
        self.locals.clear();
        self.remotes.clear();
    }

    pub(crate) fn insert(&mut self, name: String, (local, lead): (bool, bool), slot: u32) -> Option<u32> {
        let list = if local { &mut self.locals } else { &mut self.remotes };
        let previous = list.iter_mut().find(|member| member.name == name);
        let member = Member {
            name,
            slot,
            lead,
            released: false,
        };
        if let Some(previous) = previous {
            return Some(std::mem::replace(previous, member).slot);
        }
        list.push(member);
        None
    }

    pub(crate) fn remove(&mut self, name: &str, local: bool, slot: Option<u32>) -> Option<u32> {
        let list = if local { &mut self.locals } else { &mut self.remotes };
        let index = list.iter().position(|member| member.name == name)?;
        if slot.is_some() && list.get(index).map(|member| member.slot) != slot {
            return None;
        }
        Some(list.remove(index).slot)
    }

    pub(crate) fn set_reservation(&mut self, name: &str, released: bool) -> Result<bool, String> {
        let index = self.locals.iter().position(|member| member.name == name);
        let Some(index) = index else {
            return Err(format!("unknown local A2A member '{name}'"));
        };
        if self.locals.get(index).is_some_and(|member| member.released == released) {
            return Ok(false);
        }
        if !released {
            self.capacity()?;
        }
        if let Some(member) = self.locals.get_mut(index) {
            member.released = released;
        }
        Ok(true)
    }

    fn capacity(&self) -> Result<(), String> {
        let reserved = self.locals.iter().filter(|member| !member.released).count() + self.remotes.len();
        if reserved as f64 >= self.limit {
            return Err(format!(
                "A2A team '{}' reached its {}-member limit",
                self.id, self.limit
            ));
        }
        Ok(())
    }
}
