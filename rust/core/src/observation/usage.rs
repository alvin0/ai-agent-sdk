use crate::accounting::classification::Attempts;
use crate::io::bridge::sync_policy::{Fault, Host};
use serde_json::{Value, json};

pub(super) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let count = input.as_u64().unwrap_or_default();
    let mut reports = Live {
        count: usize::try_from(count).unwrap_or(usize::MAX),
        host,
    };
    if operation == "billedWithoutUsage" {
        return Ok(json!(reports.missing()?));
    }
    Ok(json!(reports.classify()?))
}

struct Live<'a, 'b> {
    count: usize,
    host: &'a mut Host<'b>,
}

impl Attempts for Live<'_, '_> {
    type Error = Fault;
    fn len(&self) -> usize {
        self.count
    }
    fn sent(&mut self, index: usize) -> Result<bool, Fault> {
        let state = (self.host)("dispatch", json!(index))?;
        Ok(!state.is_null() && state != "not-sent")
    }
    fn reported(&mut self, index: usize) -> Result<bool, Fault> {
        Ok((self.host)("usage", json!(index))? == true)
    }
    fn complete(&mut self, index: usize) -> Result<bool, Fault> {
        Ok((self.host)("coverage", json!(index))? == "complete")
    }
    fn estimated(&mut self) -> Result<bool, Fault> {
        Ok((self.host)("estimate", Value::Null)? == true)
    }
}
