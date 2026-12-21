use ai_agent_sdk::{
    TokioHost,
    core::{
        interop::{conflicting_write_scopes, dependencies_ready, dependent_release_plan},
        io::{AbortSignal, Host, HostError, Value},
        team::dispatch,
    },
};
use serde_json::json;
use std::{cell::RefCell, error::Error, rc::Rc};

#[tokio::test]
async fn replays_managed_scopes_and_dependent_release() -> Result<(), Box<dyn Error>> {
    let expected: Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/team/scheduling-glue.json"))?;
    let mut names = ["producer", "producer", "first"].into_iter();
    let names = dispatch("teamManagedDependencies", &json!(3), &mut |fact, _| {
        Ok(match fact {
            "validate" => json!(names.next()),
            "exists" => json!(true),
            _ => Value::Null,
        })
    })?;
    let overlaps = scopes(false)?;
    let after_dependency = scopes(true)?;
    let draining = working(true)?;
    let released = working(false)?;

    let ready = dependent_release_plan(3, |index, fact| {
        Ok::<u32, std::convert::Infallible>(match fact {
            0 => u32::from(index == 0) * 2,
            1 => 0,
            2 => 1,
            _ => u32::from(dependencies_ready(1, |_, fact| {
                Ok::<_, std::convert::Infallible>(u32::from(fact == 0) * 2)
            })?),
        })
    })?;
    let starts = Rc::new(RefCell::new(Vec::new()));
    let trace = Rc::clone(&starts);
    let host = TokioHost::new()?.with_callback("startWorker", async move |name, _| {
        let name = name
            .as_str()
            .ok_or_else(|| HostError::Other("Missing worker name".into()))?;
        trace.borrow_mut().extend([name.to_owned(), format!("{name}:started")]);
        Ok(Value::Null)
    });
    for index in ready {
        let name = match index {
            1 => "first",
            2 => "second",
            _ => return Err("Unexpected dependent".into()),
        };
        host.call("startWorker", json!(name), &AbortSignal::default()).await?;
    }
    assert_eq!(
        expected,
        json!({
            "names": names, "overlaps": overlaps, "afterDependency": after_dependency,
            "draining": draining, "starts": &*starts.borrow(), "released": released,
        })
    );
    Ok(())
}

fn scopes(dependency: bool) -> Result<Value, Box<dyn Error>> {
    let conflicts = conflicting_write_scopes(&[8, 115, 114, 99, 47, 102, 105, 108, 101], &[3, 115, 114, 99])?;
    Ok(dispatch(
        "teamManagedScopes",
        &json!({"policy":"warn","name":"second"}),
        &mut |fact, _| {
            Ok(match fact {
                "roots" if dependency => json!([0]),
                "roots" | "edges" => json!([]),
                "workers" => json!(1),
                "candidate" => json!({"kind":"worker","name":"producer","id":0,"active":true}),
                "conflicts" if !conflicts.is_empty() => json!(["src/file"]),
                _ => Value::Null,
            })
        },
    )?)
}

fn working(draining: bool) -> Result<Value, Box<dyn Error>> {
    Ok(dispatch("teamManagedWorking", &Value::Null, &mut |fact, _| {
        Ok(json!(draining && fact == "draining"))
    })?)
}
