use super::super::JsError;
use super::{Js, JsResult, Node, TABLES, Table, Value};
use napi::{Env, Result};
use napi_derive::napi;
use std::{collections::HashMap, rc::Rc};

#[napi(module_exports)]
fn capture(env: Env) -> Result<()> {
    let (js, frame) = Node::enter(env.raw());
    let table = js.capture().map_err(|error| match error {
        JsError::Engine(err) => err,
        JsError::Thrown(_) => napi::Error::from_reason("Could not capture JS intrinsics"),
    })?;
    drop(frame);
    let table = Rc::new(table);
    let weak = Rc::downgrade(&table);
    env.set_instance_data(table, (), |_| {})?;
    TABLES.with_borrow_mut(|tables| {
        tables.retain(|_, v| v.strong_count() != 0);
        tables.insert(env.raw(), weak);
    });
    Ok(())
}

impl Node {
    fn capture(self) -> JsResult<Self, Table> {
        let mut table = Table::default();
        let global = self.global()?;
        for (family, names) in [
            (
                "Object",
                &[
                    "getOwnPropertyDescriptor",
                    "getOwnPropertyDescriptors",
                    "getPrototypeOf",
                    "prototype",
                    "create",
                    "defineProperties",
                    "defineProperty",
                    "assign",
                    "keys",
                    "entries",
                    "fromEntries",
                    "hasOwn",
                    "freeze",
                ][..],
            ),
            (
                "Reflect",
                &["apply", "get", "set", "ownKeys", "has", "construct", "defineProperty"],
            ),
            ("JSON", &["stringify", "parse"]),
            ("Symbol", &["asyncIterator", "iterator", "for"]),
            ("Function", &["prototype"]),
            ("Promise", &["prototype", "resolve", "reject", "race", "withResolvers"]),
            ("Array", &["isArray", "from"]),
            ("WeakRef", &[]),
            ("queueMicrotask", &[]),
        ] {
            let value = self.get(&global, family)?;
            if self.is_undefined(&value) {
                continue;
            }
            let mut members = HashMap::new();
            for name in names {
                members.insert(*name, self.get(&value, name)?);
            }
            if let Some(prototype) = members.get("prototype") {
                self.capture_prototype(prototype, family, &mut table)?;
            }
            if let Value::Root(root) = &value {
                root.family.set(Some(family));
            }
            table.globals.insert(family, value);
            table.members.insert(family, members);
        }
        Ok(table)
    }

    fn capture_prototype(self, target: &Value, family: &str, table: &mut Table) -> JsResult<Self, ()> {
        let (path, methods): (_, &[&str]) = match family {
            "Function" => ("Function.prototype", &["bind", "call"]),
            "Promise" => ("Promise.prototype", &["then"]),
            _ => return Ok(()),
        };
        for name in methods {
            table
                .members
                .entry(path)
                .or_default()
                .insert(name, self.get(target, name)?);
        }
        Ok(())
    }
}
