use crate::accounting::rollup::usage_coverage_decisions;
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};

use super::constants::COVERAGE_BY_CODE;

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let count = input.as_u64().unwrap_or_default();
    if operation == "billedWithoutUsage" {
        let mut billed = 0;
        for index in 0..count {
            if dispatched(host, index)? && host("usage", json!(index))? != true {
                billed += 1;
            }
        }
        return Ok(json!(billed));
    }
    let facts = coverage(count, host)?;
    let code = usage_coverage_decisions().get(facts).copied().unwrap_or_default();
    Ok(json!(COVERAGE_BY_CODE.get(usize::from(code))))
}

fn coverage(count: u64, host: &mut Host<'_>) -> Result<usize, Fault> {
    if !any_dispatched(count, host)? {
        return Ok(0);
    }
    let mut dispatched_indices = Vec::new();
    for index in 0..count {
        if dispatched(host, index)? {
            dispatched_indices.push(index);
        }
    }
    if !dispatched_indices.is_empty() && all_complete(&dispatched_indices, host)? {
        return Ok(1 | 2);
    }
    for index in dispatched_indices {
        if host("usage", json!(index))? == true {
            return Ok(1 | 4);
        }
    }
    Ok(if host("estimate", Value::Null)? == true {
        1 | 8
    } else {
        1
    })
}

fn any_dispatched(count: u64, host: &mut Host<'_>) -> Result<bool, Fault> {
    for index in 0..count {
        if dispatched(host, index)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn dispatched(host: &mut Host<'_>, index: u64) -> Result<bool, Fault> {
    let dispatch = host("dispatch", json!(index))?;
    Ok(!dispatch.is_null() && dispatch != "not-sent")
}

fn all_complete(indices: &[u64], host: &mut Host<'_>) -> Result<bool, Fault> {
    for index in indices {
        if host("coverage", json!(index))? != "complete" {
            return Ok(false);
        }
    }
    Ok(true)
}
