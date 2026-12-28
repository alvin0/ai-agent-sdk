use super::{Js, JsResult};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let first = js.get(&args, "1")?;
    let second = js.get(&args, "2")?;
    let round = RoundResult { js, hooks };
    match method.as_str() {
        "resolve" => round.resolve(first, second, js.get(&args, "3")?),
        _ => Err(js.error("TypeError", "Unknown model round result command")),
    }
}

struct RoundResult<J: Js> {
    js: J,
    hooks: J::Value,
}

impl<J: Js> RoundResult<J> {
    fn hook(&self, key: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.hooks, key, args)
    }

    fn resolve(&self, provider: J::Value, invalid: J::Value, stripped: J::Value) -> JsResult<J> {
        let js = self.js;
        let input = js.record(&[
            ("kind", js.get(&provider, "kind")?),
            ("invalid", js.boolean(!js.is_undefined(&invalid))),
            ("stripped", stripped),
        ])?;
        let action = self.hook("agentPolicy", &[js.string("turnRoundFinish"), input])?;
        match js.text(&action).as_deref() {
            Some("invalid") => js.record(&[("kind", js.string("error")), ("failure", invalid)]),
            Some("stop") => js.record(&[("kind", js.string("stop"))]),
            _ => Ok(provider),
        }
    }
}
