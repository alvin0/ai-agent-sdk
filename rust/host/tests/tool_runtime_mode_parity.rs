use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, Host},
        mode::catalog,
        runtime::dispatch_policy,
        tool::{
            timer,
            waits::{ProgramWaits, activity_transition},
        },
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn registry_validation_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/runtime/registry-support.json"
    ))?;
    for row in rows(&fixture, "adapters") {
        let input = field(row, "input");
        let actual = dispatch_policy("registryAdapter", &json!("api"), &mut |kind, _| {
            Ok(match kind {
                "idIsString" => json!(field(input, "id").is_string()),
                "id" => field(input, "id").clone(),
                "nameIsString" => json!(field(input, "name").is_string()),
                "nameLength" => json!(field(input, "name").as_str().map_or(0, str::len)),
                _ => Value::Null,
            })
        });
        assert_eq!(
            &actual.map_or_else(|error| error, |value| json!({"value": value})),
            field(row, "outcome")
        );
    }
    for row in rows(&fixture, "defaults") {
        let input = field(row, "input");
        let mut output = serde_json::Map::new();
        let actual = dispatch_policy("registryDefaults", &Value::Null, &mut |kind, payload| {
            let key = payload.as_str().unwrap_or_default();
            let values = field(input, "inputModalities").as_array();
            Ok(match kind {
                "present" => json!(input.get(key).is_some()),
                "number" => field(input, key).clone(),
                "modalitiesLength" => json!(values.map_or(0, Vec::len)),
                "uniqueModalities" => json!(
                    values
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                ),
                "copy" | "copyList" => {
                    assert_eq!(kind == "copyList", key == "inputModalities");
                    output.insert(key.to_owned(), field(input, key).clone());
                    Value::Null
                }
                _ => Value::Null,
            })
        });
        assert_eq!(
            &actual.map_or_else(|error| error, |_| json!({"value": output})),
            field(row, "outcome")
        );
    }
    Ok(())
}

#[test]
fn control_catalog_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/deep-mode/control-catalog.json"
    ))?;
    for row in rows(&fixture, "rows") {
        let initial = field(row, "initial").as_array().ok_or("initial")?;
        let additions = field(row, "additions").as_array().ok_or("additions")?;
        let late = field(row, "late").as_array().ok_or("late")?;
        let mut controls = vec![];
        let mut iter = additions.iter();
        let mut current = &Value::Null;
        let result = catalog::dispatch("modeCatalogRegister", &json!(true), &mut |kind, payload| {
            Ok(match kind {
                "advance" => json!(iter.next().is_some_and(|next| {
                    current = next;
                    true
                })),
                "name" => current.clone(),
                "baseHas" => json!(initial.contains(&payload)),
                "register" => {
                    controls.push(payload);
                    Value::Null
                }
                _ => Value::Null,
            })
        });
        if let Some(error) = row.get("error") {
            assert_eq!(result.err().map(|fault| json!(fault.message)).as_ref(), Some(error));
            continue;
        }
        result?;
        let selected = catalog::dispatch(
            "modeCatalogOrder",
            &json!({"base": late, "controls": controls}),
            &mut |_, _| Ok(Value::Null),
        )?;
        let names = selected
            .as_array()
            .ok_or("selected")?
            .iter()
            .filter_map(Value::as_u64)
            .filter_map(|index| usize::try_from(index).ok().and_then(|index| late.get(index)).cloned())
            .chain(controls)
            .collect::<Vec<_>>();
        assert_eq!(json!(names), field(field(row, "result"), "names").clone());
    }
    Ok(())
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn rows<'a>(fixture: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    fixture[key].as_array().into_iter().flatten()
}

enum Callback {
    Activity { name: String, direct: bool, current: bool },
    Observer(String),
    Timer(u32),
}

enum Ticket {
    Wait(u32),
    Subscription(u32),
}

#[derive(Default)]
struct Replay {
    state: ProgramWaits,
    now: f64,
    deadline: Option<(f64, String)>,
    tickets: BTreeMap<String, Ticket>,
    callbacks: BTreeMap<u32, Callback>,
    order: Vec<Value>,
}

impl Replay {
    fn subscriber(&mut self, name: &str, callback: Callback) {
        let signed = self.state.subscribe(0);
        let id = unsigned(signed);
        self.tickets.insert(name.to_owned(), Ticket::Subscription(id));
        self.callbacks.insert(id, callback);
        if signed > 0.0 {
            self.notify(id, true);
        }
    }

    fn publish(&mut self, waiting: bool) {
        let mut id = self.state.next_subscriber(0);
        while id != 0 {
            self.notify(id, waiting);
            id = self.state.next_subscriber(id);
        }
    }

    fn notify(&mut self, id: u32, waiting: bool) {
        match self.callbacks.get_mut(&id) {
            Some(Callback::Activity { name, direct, current }) => {
                if let Some(next) = activity_transition(*direct, *current, waiting) {
                    self.order
                        .extend([json!([name, current, false]), json!([name, next, true])]);
                    *current = next;
                }
            }
            Some(Callback::Observer(name)) => self.order.push(json!([name, waiting])),
            Some(Callback::Timer(timer)) => {
                let timer = *timer;
                self.update_timer(timer, waiting);
            }
            None => {}
        }
    }

    fn update_timer(&mut self, timer: u32, waiting: bool) {
        let delay = self.state.timer_event(timer, waiting, self.now);
        if waiting && self.deadline.take().is_some() {
            self.order.push(json!(["cancel"]));
        }
        if delay >= 0.0 {
            self.arm(delay, "deadline");
        }
    }

    fn arm(&mut self, delay: f64, name: &str) {
        self.deadline = Some((self.now + delay, name.to_owned()));
        self.order.push(json!(["arm", unsigned(delay)]));
    }

    fn release(&mut self, name: &str) {
        match self.tickets.remove(name) {
            Some(Ticket::Wait(id)) if self.state.release(id) => self.publish(false),
            Some(Ticket::Subscription(id)) => {
                self.state.unsubscribe(id);
                match self.callbacks.remove(&id) {
                    Some(Callback::Activity { name, current, .. }) => self.order.push(json!([name, current, false])),
                    Some(Callback::Timer(timer)) => self.state.drop_timer(timer),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    async fn step(&mut self, step: &[Value], host: &TokioHost, signal: &AbortSignal) -> TestResult {
        let [operation, identifier, args @ ..] = step else {
            return Err("invalid step".into());
        };
        let name = identifier.as_str().unwrap_or_default();
        match operation.as_str().unwrap_or_default() {
            "activity" => {
                let direct = args.first().and_then(Value::as_bool).ok_or("activity")?;
                self.order.push(json!([name, direct, true]));
                self.subscriber(
                    name,
                    Callback::Activity {
                        name: name.to_owned(),
                        direct,
                        current: direct,
                    },
                );
            }
            "timer" => {
                let delay = args.first().and_then(Value::as_f64).ok_or("timer")?;
                let timer = self.state.timer(delay, self.now);
                self.arm(delay, name);
                self.subscriber(name, Callback::Timer(timer));
            }
            "start" => {
                let signed = self.state.start();
                self.tickets.insert(name.to_owned(), Ticket::Wait(unsigned(signed)));
                if signed > 0.0 {
                    self.publish(true);
                }
            }
            "subscribe" => self.subscriber(name, Callback::Observer(name.to_owned())),
            "release" => self.release(name),
            "advance" => {
                self.now += identifier.as_f64().ok_or("advance")?;
                if self.deadline.as_ref().is_some_and(|(at, _)| *at <= self.now)
                    && let Some((_, name)) = self.deadline.take()
                {
                    timer::wait(host, signal, 0).await?;
                    self.order.push(json!(["expire", name]));
                }
            }
            _ => return Err("unknown replay step".into()),
        }
        for record in self.order.drain(..) {
            host.call("record", record, signal).await?;
        }
        Ok(())
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Rust wait IDs are unsigned integers"
)]
fn unsigned(signed: f64) -> u32 {
    signed.abs() as u32
}

#[tokio::test(flavor = "current_thread")]
async fn program_wait_schedule_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!("../../../tests/fixtures/parity/tool/program-waits.json"))?;
    let order = Rc::new(RefCell::new(Vec::new()));
    let records = Rc::clone(&order);
    let host = TokioHost::new()?.with_callback("record", async move |record, _| {
        records.borrow_mut().push(record);
        Ok(Value::Null)
    });
    let signal = AbortSignal::default();
    let mut replay = Replay::default();
    for step in rows(&fixture, "steps") {
        replay.step(step.as_array().ok_or("step")?, &host, &signal).await?;
    }
    assert_eq!(&json!(*order.borrow()), field(&fixture, "order"));
    Ok(())
}

#[test]
fn json_write_guard_matches_typescript() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/tool/json-write-guard.json"
    ))?;
    for row in rows(&fixture, "rows") {
        let input = field(row, "input");
        let content = field(input, "content");
        let reply = ai_agent_sdk::core::agent_policy::binding("toolJsonWrite", &input.to_string(), |kind, _| {
            Ok(json!({"value": match kind {
                "content" => content,
                "syntax" => field(row, "syntax"),
                _ => &Value::Null,
            }})
            .to_string())
        })?;
        let reply: Value = serde_json::from_str(&reply)?;
        let actual = field(&reply, "value");
        let expected = field(row, "outcome");
        if expected.is_null() {
            assert!(actual.is_null());
        } else {
            let expected_message = field(expected, "message").as_str().ok_or("message")?;
            let actual_message = actual.as_str().ok_or("diagnostic")?;
            assert_eq!(actual_message, expected_message);
        }
    }
    Ok(())
}
