//! Admit program graphs in one pass over a captured entry. The host supplies
//! data and identity tags only. Only admitted grants become execution scopes.
use super::{Admission, GrantFault, GrantRow, MAX_GRANTS, validate_options};
use crate::{
    agent_mode::control_names::{COMPLETE, REQUEST_USER_INPUT},
    entry_snapshot::{Node, Snapshot},
    io::bridge::policy::Fault,
    js_json_utf16,
    leaf::capability_data::bounded_text,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
mod open;
pub(crate) mod turn;

#[derive(Deserialize, PartialEq)]
enum Purpose {
    Grants,
    Programs,
    Turn,
    Agent,
}
type Input = Snapshot<Purpose>;
type Result<T> = std::result::Result<T, GrantFault>;
use GrantFault::Data;

// Symbol keys are carried separately from literal string keys. The host
// preserves identity for SDK-owned arrays and default source selectors.
const HIDDEN: &str = "\0s0";
const CONSTRAINTS: &str = "\0s1";
const INHERITED: u32 = 0;
const DEFAULT_SOURCE: u32 = 1;

struct Names<'a>(HashMap<&'a str, u32>);
impl<'a> Names<'a> {
    fn new() -> Self {
        Self(HashMap::from([("", 0), (COMPLETE, 1), (REQUEST_USER_INPUT, 2)]))
    }
    fn slot(&mut self, name: &'a str) -> Result<u32> {
        let next = u32::try_from(self.0.len()).map_err(|_| GrantFault::Packet)?;
        Ok(*self.0.entry(name).or_insert(next))
    }
    fn fault(&self, fault: GrantFault) -> Fault {
        let key = |slot| {
            self.0
                .iter()
                .find_map(|(k, v)| (*v == slot).then_some(*k))
                .unwrap_or_default()
        };
        let message = match fault {
            Data(message) => message.to_owned(),
            GrantFault::Packet => "Invalid program grant packet".into(),
            GrantFault::Name => "program grant tool must be a non-empty string".into(),
            GrantFault::Reserved(n) => format!("Reserved SDK control tool: {}", key(n)),
            GrantFault::Duplicate(n) => format!("program \"{}\" is granted twice", key(n)),
            GrantFault::Control => format!("Cannot grant top-level control {COMPLETE}"),
            GrantFault::Calls(n) => {
                return Fault::new(
                    "RangeError",
                    format!(
                        "program \"{}\" maxCalls must be an integer from 1 to {}",
                        key(n),
                        crate::agent_loop::program_constants::MAX_PROGRAM_CALLS
                    ),
                );
            }
            GrantFault::Exposure(n) => {
                format!("program \"{}\" exposure must be both or code-only", key(n))
            }
            GrantFault::Nested(n, c) => {
                return Fault::new(
                    "RangeError",
                    format!("program \"{}\" may not call program \"{}\"", key(n), key(c)),
                );
            }
        };
        Fault::new("TypeError", message)
    }
}
fn field(v: Option<&Value>) -> Result<&Value> {
    let value = v.ok_or(Data("Required composition data field is absent"))?;
    if value.as_array().is_some_and(Vec::is_empty) {
        return Err(Data("Composition metadata must not use accessors"));
    }
    Ok(value)
}
fn selectors<'a>(input: &'a Input, value: Option<&'a Value>, names: &mut Names<'a>) -> Result<(Vec<u32>, Vec<Value>)> {
    let node = input
        .resolve(value)
        .filter(|n| n.length().is_some())
        .ok_or(Data("Expected a composition data array"))?;
    if node.brand() != Some(INHERITED) && node.length() > Some(u32::from(super::access::ALLOW_ENTRIES)) {
        return Err(Data("Composition array exceeds its bound"));
    }
    let mut ids = Vec::new();
    let mut selectors = Vec::new();
    for item in node.items() {
        let item = field(item)?;
        if let Some(name) = item.as_str().filter(|v| !v.is_empty()) {
            ids.push(names.slot(name)?);
            selectors.push(json!({"kind":"tool","name":name}));
        } else {
            let entry = input
                .resolve(Some(item))
                .filter(|n| n.length().is_none())
                .ok_or(Data("Expected a composition data object"))?;
            if entry.own_keys().count() != 1 {
                return Err(Data("Expected a single source selector in allow"));
            }
            let source = bounded_text(
                field(entry.get("source"))?.as_str(),
                f64::from(super::access::SOURCE_BYTES),
            )
            .map_err(|_| Data("Invalid bounded composition text"))?;
            ids.push(0);
            selectors.push(json!({"kind":"source","id":source,"explicit":entry.brand()!=Some(DEFAULT_SOURCE)}));
        }
    }
    Ok((ids, selectors))
}

const TOO_MANY: &str = "experimentalPrograms must be an array of at most 16 grants";

/// Register an SDK catalog without serializing its names or selectors into a binding packet.
pub(crate) fn check_graph<'a, I>(
    grants: impl ExactSizeIterator<Item = (&'a str, I, u16)>,
) -> std::result::Result<(), String>
where
    I: Iterator<Item = &'a str>,
{
    if u32::try_from(grants.len()).unwrap_or(u32::MAX) > MAX_GRANTS {
        return Err(TOO_MANY.into());
    }
    let mut names = Names::new();
    let mut admission = Admission::default();
    let result = (|| {
        let mut rows = Vec::with_capacity(grants.len());
        for (name, literals, maximum) in grants {
            let id = names.slot(name)?;
            admission.register(id)?;
            let ids = literals.map(|name| names.slot(name)).collect::<Result<Vec<_>>>()?;
            let calls = Some(f64::from(maximum));
            validate_options(id, &ids, calls, 0)?;
            rows.push(GrantRow(id, ids, calls, 0));
        }
        admission.finish(&rows)
    })();
    result.map_err(|fault| names.fault(fault).message)
}

fn grant_name(grant: &Node) -> Result<&str> {
    if grant.length().is_some()
        || grant
            .own_keys()
            .any(|k| !matches!(k, "tool" | "allow" | "maxCalls" | "exposure" | HIDDEN | CONSTRAINTS))
    {
        return Err(Data("Unsupported program grant option"));
    }
    Ok(grant.get("tool").and_then(Value::as_str).unwrap_or_default())
}

fn programs<'a>(input: &'a Input, root: &'a Node, names: &mut Names<'a>) -> Result<Value> {
    let restricted = input.purpose == Purpose::Programs && root.get("restricted").is_some_and(|r| r == true);
    let provider = root.get("providerTool").and_then(Value::as_str);
    let value = root.get("experimentalPrograms");
    if value.is_none() && input.purpose != Purpose::Grants {
        return Ok(Value::Null);
    }
    let list = input
        .resolve(value)
        .filter(|n| n.length().is_some_and(|n| n <= MAX_GRANTS))
        .ok_or(Data(TOO_MANY))?;
    let mut admission = Admission::default();
    let mut rows = Vec::new();
    let mut grants = Vec::new();
    for item in list.items() {
        let grant = input.resolve(item).ok_or(Data("program grant must be an object"))?;
        let tool = grant_name(grant)?;
        if !crate::team::worker_launch::inherited_program(restricted, provider == Some(tool)) {
            continue;
        }
        let id = names.slot(tool)?;
        admission.register(id)?;
        let (ids, allow) = selectors(input, grant.get("allow"), names)?;
        let calls = grant.get("maxCalls").and_then(Value::as_f64);
        let exposure = match grant.get("exposure") {
            None => 0,
            Some(v) if v == "both" => 1,
            Some(v) if v == "code-only" => 2,
            _ => 3,
        };
        validate_options(id, &ids, calls, exposure)?;
        let hidden = grant
            .get(HIDDEN)
            .map(|v| selectors(input, Some(v), names).map(|(_, list)| list))
            .transpose()?;
        let mut constraints = Vec::new();
        if let Some(scopes) = input.resolve(grant.get(CONSTRAINTS)) {
            for scope in scopes.items() {
                constraints.push(selectors(input, scope, names)?.1);
            }
        }
        rows.push(GrantRow(id, ids, calls, exposure));
        grants.push(json!({
            "tool":tool, "codeOnly":exposure==2, "maxCalls":grant.get("maxCalls"),
            "allow":allow, "constraints":constraints, "inheritedHidden":hidden
        }));
    }
    admission.finish(&rows)?;
    if grants.is_empty() || input.purpose == Purpose::Grants {
        return Ok(Value::Null);
    }
    Ok(project(input, root, grants, provider.filter(|_| restricted)))
}

fn project(input: &Input, root: &Node, grants: Vec<Value>, provider: Option<&str>) -> Value {
    let native: Vec<_> = input
        .resolve(root.get("nativeTools"))
        .into_iter()
        .flat_map(Node::items)
        .filter_map(|tool| input.resolve(tool)?.get("name"))
        .collect();
    let forced = input
        .resolve(root.get("toolChoice"))
        .filter(|n| n.get("type").is_some_and(|v| v == "tool"))
        .and_then(|n| n.get("name"));
    let mut config = json!({"grants":grants,"native":native,"forced":forced});
    if let (Some(object), Some(name)) = (config.as_object_mut(), provider) {
        object.insert("roleProgram".into(), json!(name));
    }
    config
}

fn read(packet: &str) -> std::result::Result<Value, Fault> {
    let invalid = || Fault::new("TypeError", "Invalid program grant packet");
    let input: Input = serde_json::from_str(&js_json_utf16::encode(packet)).map_err(|_| invalid())?;
    let root = input.root().ok_or_else(invalid)?;
    let mut names = Names::new();
    let mut result = if matches!(input.purpose, Purpose::Turn | Purpose::Agent) {
        turn::admit(&input, root)?
    } else {
        json!({})
    };
    let config = programs(&input, root, &mut names).map_err(|f| names.fault(f))?;
    if !config.is_null() {
        result
            .as_object_mut()
            .ok_or_else(invalid)?
            .insert("programs".into(), config);
    }
    if matches!(input.purpose, Purpose::Turn | Purpose::Agent) {
        use crate::run_engine::host_executor::{HostAction, HostOperation};
        return match open::Open(&input, root).resume(Some(result)) {
            HostAction::Effect(action) => Ok(json!(action)),
            HostAction::Throw(error) => Err(error),
            HostAction::Finish(()) => Err(invalid()),
        };
    }
    Ok(result)
}
pub(super) fn admit(packet: &str) -> String {
    js_json_utf16::decode(read(packet).unwrap_or_else(|error| json!({"error":error})).to_string())
}

#[cfg(test)]
mod tests {
    use super::admit;
    use serde_json::{Value, json};
    fn packet(allow: Value) -> Value {
        json!({"purpose":"Turn","nodes":[
            [null,null,{"experimentalPrograms":[1]}],
            [1,null,{"0":[2]}],
            [null,null,{"tool":"program","maxCalls":4,"allow":[3],"exposure":"code-only"}],
            allow
        ]})
    }
    #[test]
    fn inherited_names_are_checked_beyond_the_explicit_list_cap() {
        let mut items = serde_json::Map::new();
        for i in 0..65 {
            items.insert(i.to_string(), json!("read"));
        }
        assert!(admit(&packet(json!([65, null, items])).to_string()).contains("exceeds its bound"));
        assert!(admit(&packet(json!([65, 0, items])).to_string()).contains("codeOnly"));
        items.insert("64".into(), json!("program"));
        assert!(admit(&packet(json!([65, 0, items])).to_string()).contains("may not call"));
    }
    #[test]
    fn descriptor_error_follows_name_admission() {
        let mut input = packet(json!([1,null,{"0":[]}]));
        assert!(admit(&input.to_string()).contains("accessors"));
        if let Some(tool) = input.pointer_mut("/nodes/2/2/tool") {
            *tool = json!("");
        }
        assert!(admit(&input.to_string()).contains("non-empty string"));
    }
    #[test]
    fn reject_unknown_undefined_fields_but_allow_absent_exposure() {
        let check = |key: &str| {
            let mut grant = json!({"tool":"run","allow":[3],"maxCalls":1});
            if let Some(row) = grant.as_object_mut() {
                row.insert(key.into(), json!([null]));
            }
            admit(
                &json!({"purpose":"Grants","nodes":[
                    [null,null,{"experimentalPrograms":[1]}],[1,null,{"0":[2]}],
                    [null,null,grant],[0,null,{}]
                ]})
                .to_string(),
            )
        };
        assert_eq!(check("exposure"), "{}");
        assert!(check("unused").contains("Unsupported program grant option"));
    }
    #[test]
    fn turn_bounds_mode_and_timers() {
        let check = |options| {
            let limits = json!({"maxTotalTokens":1,"finalReportReserveTokens":1});
            admit(&json!({"purpose":"Agent","nodes":[[null,null,options],[null,null,limits]]}).to_string())
        };
        assert!(check(json!({"bounds":[1]})).contains("below maxTotalTokens"));
        assert!(check(json!({"mode":"deep-human-in-loop"})).contains("requires a UserInputBroker"));
        assert!(check(json!({"mode":"fast"})).contains("unsupported agent mode"));
        assert!(check(json!({"modelTimeoutMs":0})).contains("RangeError"));
        assert!(check(json!({"modelTimeoutMs":1500.5})).contains("\"totalMs\":1500"));
        assert!(check(json!({"maxTurns":0})).contains("maxTurns must be"));
        assert!(check(json!({"maxTurns":1, "note":"mine"})).contains("\"maxTurns\":1"));
    }
}
