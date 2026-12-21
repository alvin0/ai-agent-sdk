use super::{
    Js, JsResult,
    approval::{BrokerKind, interactive},
};
use crate::{
    js_glue::{Type, callback::callback_with},
    mode::user_input::{MISSING_ANSWERS, ResponseProblem},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let value = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("problem") => response_problem(js, &value, &js.get(args, "2")?),
        Some("interactive") => interactive(js, &value, hooks, BrokerKind::UserInput),
        Some("fixed") => {
            let request = callback_with(js, &value, |js, value, args| {
                let value = if js.type_of(&value) == Type::Function {
                    let request = args.first().cloned().unwrap_or_else(|| js.undefined());
                    js.invoke(&value, &js.undefined(), &[request])?
                } else {
                    value
                };
                js.call(&js.global_value("Promise")?, "resolve", &[value])
            })?;
            js.record(&[("request", request)])
        }
        _ => Err(js.error("TypeError", "Unknown user-input operation")),
    }
}

pub(super) fn response_problem<J: Js>(js: J, questions: &J::Value, response: &J::Value) -> JsResult<J> {
    let answers = js.opt_get(response, "answers")?;
    if js.type_of(&answers) != Type::Object || js.is_array(&answers)? {
        return Ok(js.string(MISSING_ANSWERS));
    }
    let id = js.function(move |[question, _, _]| js.get(&question, "id"))?;
    let expected = js.new_instance("Set", &[js.call(questions, "map", &[id])?])?;
    for id in js.elements(&js.call(&js.global_value("Array")?, "from", std::slice::from_ref(&expected))?)? {
        let answer = js.call(&js.global_value("Reflect")?, "get", &[answers.clone(), id.clone()])?;
        if !valid_answer(js, &answer)? {
            return problem(js, ResponseProblem::Invalid, id);
        }
    }
    let keys = js.call(&js.global_value("Object")?, "keys", &[answers])?;
    for id in js.elements(&keys)? {
        if !js.truthy(&js.call(&expected, "has", std::slice::from_ref(&id))?) {
            return problem(js, ResponseProblem::Unknown, id);
        }
    }
    Ok(js.undefined())
}

fn valid_answer<J: Js>(js: J, answer: &J::Value) -> JsResult<J, bool> {
    if js.type_of(answer) != Type::Object || !js.is_array(&js.get(answer, "answers")?)? {
        return Ok(false);
    }
    let length = js.get(&js.get(answer, "answers")?, "length")?;
    if !js.numeric(&length).is_some_and(|length| length > 0.0) {
        return Ok(false);
    }
    let valid = js.function(move |[value, _, _]| {
        let valid = js.type_of(&value) == Type::String && {
            let trim = js.call(&value, "trim", &[])?;
            js.numeric(&js.get(&trim, "length")?).is_some_and(|length| length > 0.0)
        };
        Ok(js.boolean(valid))
    })?;
    Ok(js.truthy(&js.call(&js.get(answer, "answers")?, "every", &[valid])?))
}

fn problem<J: Js>(js: J, problem: ResponseProblem, id: J::Value) -> JsResult<J> {
    js.call(&js.string(problem.prefix()), "concat", &[id, js.string("\"")])
}
