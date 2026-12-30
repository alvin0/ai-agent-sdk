//! A step's tool-call admission: reservations confirm into spent budget or
//! release back, and nested callers keep the step's Rust state alive.

use std::{cell::Cell, rc::Rc};

use super::{Js, JsResult};

pub(super) fn create<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let limit = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let ceiling = if js.text(&limit).as_deref() == Some("unbounded") {
        js.number(f64::INFINITY)
    } else {
        js.call(&js.global_value("Math")?, "max", &[js.number(0.0), limit])?
    };
    let runtime = js.call(&hooks, "requireToolRuntime", &[])?;
    let admission = js.construct(&js.get_static(&runtime, "ToolAdmission")?, &[ceiling])?;
    let references = Rc::new(Cell::new(1_i64));
    let release = {
        let (admission, references) = (admission.clone(), Rc::clone(&references));
        js.function(move |_| {
            references.set(references.get() - 1);
            if references.get() == 0 {
                free(js, &admission)?;
            }
            Ok(js.undefined())
        })?
    };
    let reserve = {
        let admission = admission.clone();
        js.function(move |[exempt, _, _]| {
            if !js.truthy(&js.call(&admission, "reserve", std::slice::from_ref(&exempt))?) {
                return Ok(js.undefined());
            }
            reservation(js, admission.clone(), exempt)
        })?
    };
    let budgeted = js.function(move |_| js.get_static(&admission, "budgeted"))?;
    let retain = {
        let release = release.clone();
        js.function(move |_| {
            references.set(references.get() + 1);
            Ok(release.clone())
        })?
    };
    let result = js.record(&[("reserve", reserve)])?;
    let getter = js.record(&[
        ("get", budgeted),
        ("enumerable", js.boolean(true)),
        ("configurable", js.boolean(true)),
    ])?;
    js.call(
        &js.global_value("Object")?,
        "defineProperty",
        &[result.clone(), js.string("budgeted"), getter],
    )?;
    js.define(&result, "retain", &retain)?;
    js.define(&result, "close", &release)?;
    Ok(result)
}

/// One reservation; the first of `confirm` or `release` settles it.
fn reservation<J: Js>(js: J, admission: J::Value, exempt: J::Value) -> JsResult<J> {
    let ticket = Rc::new(crate::scheduling::ToolReservation::new(js.truthy(&exempt)));
    let finish = |confirmed: bool| {
        let (admission, exempt, ticket) = (admission.clone(), exempt.clone(), Rc::clone(&ticket));
        js.function(move |_| {
            if let Some(confirmed) = ticket.settle(confirmed) {
                js.call(&admission, "settle", &[exempt.clone(), js.boolean(confirmed)])?;
            }
            Ok(js.undefined())
        })
    };
    js.record(&[
        ("budgeted", js.boolean(ticket.budgeted())),
        ("confirm", finish(true)?),
        ("release", finish(false)?),
    ])
}

/// `admission.free?.()` when the binding owns native memory.
fn free<J: Js>(js: J, admission: &J::Value) -> JsResult<J, ()> {
    // A retained reservation can still settle after the scheduling owner closes.
    if !super::engine_handles::manual(js)? || !js.has(admission, "free")? {
        return Ok(());
    }
    let free = js.get_static(admission, "free")?;
    if !js.nullish(&free) {
        js.invoke(&free, admission, &[])?;
    }
    Ok(())
}
