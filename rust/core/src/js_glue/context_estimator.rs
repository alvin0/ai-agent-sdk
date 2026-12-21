use std::{cell::RefCell, rc::Rc};

use super::{Js, JsResult};
use crate::memory::estimate_context_cost;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get_static(args, "0")?;
    let value = js.get_static(args, "1")?;
    let capture = Capture {
        js,
        array_reduce: js.get_static(args, "2")?,
        read_text_lengths: js.get_static(args, "4")?,
        packed: js.truthy(&js.get_static(args, "3")?),
    };
    match js.text(&operation).as_deref() {
        Some("total") => capture.context(value, false),
        Some("measured") => capture.context(value, true),
        Some("message") => Ok(js.number(capture.message(&value)?)),
        Some("block") => Ok(js.number(capture.block(&value)?)),
        _ => Err(js.error("TypeError", "Unknown context estimator operation")),
    }
}

#[derive(Clone)]
struct Capture<J: Js> {
    js: J,
    array_reduce: J::Value,
    read_text_lengths: J::Value,
    packed: bool,
}

impl<J: Js> Capture<J> {
    fn context(&self, input: J::Value, measured: bool) -> JsResult<J> {
        let js = self.js;
        let estimates = if measured {
            let length = js.get_static(&js.get_static(&input, "messages")?, "length")?;
            Some(js.new_instance("Float64Array", &[length])?)
        } else {
            None
        };
        let system = if js.is_undefined(&js.get_static(&input, "system")?) {
            0.0
        } else {
            self.number_length(&js.get_static(&input, "system")?)?
        };
        let messages = js.get_static(&input, "messages")?;
        let reduce = js.get_static(&messages, "reduce")?;
        let total = if js.equal(&reduce, &self.array_reduce) {
            self.context_program((&input, &messages), system, estimates.as_ref())?
        } else {
            let capture = self.clone();
            let output = estimates.clone();
            let measure = js.function(move |[total, message, index]| {
                let cost = capture.message(&message)?;
                capture.set_estimate(output.as_ref(), &index, cost)?;
                Ok(js.number(capture.number(total)? + cost))
            })?;
            let total = js.invoke(&reduce, &messages, &[measure, js.number(0.0)])?;
            let tools = js.get_static(&input, "tools")?;
            system_tokens(system) + self.number(total)? + self.reduce_schemas(&tools)? + 8.0
        };
        match estimates {
            Some(estimates) => js.record(&[("total", js.number(total)), ("estimates", estimates)]),
            None => Ok(js.number(total)),
        }
    }

    fn context_program(
        &self,
        (input, messages): (&J::Value, &J::Value),
        system: f64,
        estimates: Option<&J::Value>,
    ) -> JsResult<J, f64> {
        let js = self.js;
        let state = Rc::new(RefCell::new((Vec::new(), Vec::new())));
        let capture = self.clone();
        let inner = Rc::clone(&state);
        let measure = js.function(move |[_, message, index]| {
            let mut words = Vec::new();
            capture.message_words(&message, &mut words)?;
            let (program, positions) = &mut *inner.borrow_mut();
            program.extend(words);
            positions.push(index);
            Ok(js.number(0.0))
        })?;
        js.invoke(&self.array_reduce, messages, &[measure, js.number(0.0)])?;
        let (body, positions) = std::mem::take(&mut *state.borrow_mut());
        let tools = js.get_static(input, "tools")?;
        let (schemas, opaque_total) = self.schemas(&tools)?;
        let mut words = vec![system, count(positions.len()), count(schemas.len())];
        words.extend(body);
        words.extend(schemas);
        self.apply_overridden_width_scan(&mut words)?;
        let costs = self.cost(&words)?;
        let (total, costs) = costs.split_first().ok_or_else(|| self.invalid_program())?;
        for (index, cost) in positions.iter().zip(costs) {
            self.set_estimate(estimates, index, *cost)?;
        }
        Ok(match opaque_total {
            Some(tools) => system_tokens(system) + costs.iter().sum::<f64>() + tools + 8.0,
            None => *total,
        })
    }

    // Native callers could observe the previously packed transport through an
    // overridden width check. The normal path already has the exact Rust words.
    fn apply_overridden_width_scan(&self, words: &mut [f64]) -> JsResult<J, ()> {
        if !self.packed || !(48..=1_048_576).contains(&words.len()) {
            return Ok(());
        }
        let js = self.js;
        let prototype = js.get_static(&js.global_value("Array")?, "prototype")?;
        let descriptor = js.call_static(
            &js.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[prototype, js.string("every")],
        )?;
        if js.is_undefined(&js.opt_get_static(&descriptor, "get")?) {
            return Ok(());
        }
        let values: Vec<_> = words.iter().map(|word| js.number(*word)).collect();
        let is_word = js.function(move |[word, _, _]| {
            let word = js.numeric(&word).unwrap_or(f64::NAN);
            Ok(js.boolean((0.0..=65_535.0).contains(&word) && word.fract() == 0.0))
        })?;
        let values = js.array(&values)?;
        if js.truthy(&js.call_static(&values, "every", &[is_word])?) {
            let narrow = js.new_instance("Uint16Array", &[values])?;
            for (index, word) in words.iter_mut().enumerate() {
                *word = js.numeric(&js.get(&narrow, &index.to_string())?).unwrap_or_default();
            }
        }
        Ok(())
    }

    fn schemas(&self, tools: &J::Value) -> JsResult<J, (Vec<f64>, Option<f64>)> {
        let js = self.js;
        if js.nullish(tools) {
            return Ok((Vec::new(), None));
        }
        let reduce = js.get_static(tools, "reduce")?;
        if !js.equal(&reduce, &self.array_reduce) {
            return Ok((Vec::new(), Some(self.invoke_schema_reduce(tools, &reduce)?)));
        }
        let lengths = Rc::new(RefCell::new(Vec::new()));
        let capture = self.clone();
        let inner = Rc::clone(&lengths);
        let visit = js.function(move |[_, schema, _]| {
            let length = capture.json_length(&schema)?;
            inner.borrow_mut().push(length);
            Ok(js.number(0.0))
        })?;
        js.invoke(&reduce, tools, &[visit, js.number(0.0)])?;
        Ok((std::mem::take(&mut *lengths.borrow_mut()), None))
    }

    fn reduce_schemas(&self, tools: &J::Value) -> JsResult<J, f64> {
        if self.js.nullish(tools) {
            return Ok(0.0);
        }
        self.invoke_schema_reduce(tools, &self.js.get_static(tools, "reduce")?)
    }

    fn invoke_schema_reduce(&self, tools: &J::Value, reduce: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        let capture = self.clone();
        let add = js.function(move |[total, schema, _]| {
            Ok(js.number(capture.number(total)? + system_tokens(capture.json_length(&schema)?) + 8.0))
        })?;
        let result = js.invoke(reduce, tools, &[add, js.number(0.0)])?;
        if js.nullish(&result) {
            Ok(0.0)
        } else {
            self.number(result)
        }
    }

    fn message(&self, message: &J::Value) -> JsResult<J, f64> {
        if self.js.is_undefined(message) {
            return Ok(0.0);
        }
        let mut words = vec![0.0, 1.0, 0.0];
        self.message_words(message, &mut words)?;
        self.message_cost(&words)
    }

    fn block(&self, block: &J::Value) -> JsResult<J, f64> {
        let mut words = vec![0.0, 1.0, 0.0];
        self.block_words(block, &mut words)?;
        words.push(2.0);
        Ok(self.message_cost(&words)? - 4.0)
    }

    fn message_words(&self, message: &J::Value, words: &mut Vec<f64>) -> JsResult<J, ()> {
        let content = self.js.get_static(message, "content")?;
        self.block_list(&content, words, Some(message))?;
        words.push(2.0);
        Ok(())
    }

    fn block_list(&self, content: &J::Value, words: &mut Vec<f64>, message: Option<&J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        let nested = message.is_none();
        let reduce = js.get_static(content, "reduce")?;
        if js.equal(&reduce, &self.array_reduce) && js.is_array(content)? {
            if nested {
                words.push(1.0);
            }
            self.capture_array(content, message, words)?;
            if nested {
                words.push(2.0);
            }
        } else {
            let capture = self.clone();
            let add =
                js.function(move |[total, block, _]| Ok(js.number(capture.number(total)? + capture.block(&block)?)))?;
            let initial = if nested { 8.0 } else { 0.0 };
            let result = js.invoke(&reduce, content, &[add, js.number(initial)])?;
            words.extend([10.0, self.number(result)?]);
        }
        Ok(())
    }

    fn capture_array(&self, content: &J::Value, message: Option<&J::Value>, words: &mut Vec<f64>) -> JsResult<J, ()> {
        let js = self.js;
        if let Some(message) = message
            && self.capture_detached_text(content, message, words)?
        {
            return Ok(());
        }
        let length = self.number(js.get_static(content, "length")?)?;
        let mut index = 0_u32;
        while f64::from(index) < length {
            if let Some(block) = js.indexed(content, index)? {
                self.block_words(&block, words)?;
            }
            index += 1;
        }
        Ok(())
    }

    fn capture_detached_text(&self, content: &J::Value, message: &J::Value, words: &mut Vec<f64>) -> JsResult<J, bool> {
        let js = self.js;
        let lengths = js.invoke(
            &self.read_text_lengths,
            &js.undefined(),
            &[message.clone(), content.clone(), js.string("text")],
        )?;
        let Some(lengths) = js.text(&lengths) else {
            return Ok(false);
        };
        for length in lengths.split_terminator(',') {
            let units = length.parse::<u32>().map_err(|_| self.invalid_program())?;
            words.extend([3.0, f64::from(units)]);
        }
        Ok(true)
    }

    fn block_words(&self, block: &J::Value, words: &mut Vec<f64>) -> JsResult<J, ()> {
        let js = self.js;
        let kind = js.get_static(block, "type")?;
        let length = |key| self.number_length(&js.get_static(block, key)?);
        match js.text(&kind).as_deref() {
            Some("text") => words.extend([3.0, length("text")?]),
            Some("reasoning") => {
                words.extend([
                    4.0,
                    length("text")?,
                    self.json_length(&js.get_static(block, "providerState")?)?,
                ]);
            }
            Some("image") => {
                let detail = js.get_static(block, "detail")?;
                let tag = match js.text(&detail).as_deref() {
                    Some("low") => 0.0,
                    Some("auto" | "high") => 1.0,
                    Some("original") => 2.0,
                    _ if js.nullish(&detail) => 1.0,
                    _ => -1.0,
                };
                words.extend([5.0, tag]);
            }
            Some("document") => {
                let pages = js.get_static(block, "pages")?;
                words.extend([6.0, js.numeric(&pages).unwrap_or_default()]);
            }
            Some("tool-call") => words.extend([7.0, length("name")?, length("arguments")?]),
            Some("tool-result") => self.block_list(&js.get_static(block, "content")?, words, None)?,
            Some("native-tool-call") => words.extend([8.0, self.json_length(block)?]),
            _ => words.extend([9.0, self.json_length(block)?]),
        }
        Ok(())
    }

    fn set_estimate(&self, estimates: Option<&J::Value>, index: &J::Value, cost: f64) -> JsResult<J, ()> {
        if let Some(estimates) = estimates {
            let js = self.js;
            js.call_static(
                &js.global_value("Reflect")?,
                "set",
                &[estimates.clone(), index.clone(), js.number(cost)],
            )?;
        }
        Ok(())
    }

    fn number(&self, value: J::Value) -> JsResult<J, f64> {
        super::model_metadata::number(self.js, value)
    }

    fn number_length(&self, value: &J::Value) -> JsResult<J, f64> {
        self.js
            .string_units(value)
            .map_or_else(|| self.number(self.js.get_static(value, "length")?), Ok)
    }

    fn json_length(&self, value: &J::Value) -> JsResult<J, f64> {
        let js = self.js;
        match js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(value)) {
            Ok(encoded) if js.is_undefined(&encoded) => Ok(0.0),
            Ok(encoded) => self.number_length(&encoded),
            Err(error) => {
                js.caught(error)?;
                self.number_length(&js.global_call("String", std::slice::from_ref(value))?)
            }
        }
    }

    fn cost(&self, words: &[f64]) -> JsResult<J, Vec<f64>> {
        estimate_context_cost(words).map_err(|_| self.invalid_program())
    }

    fn message_cost(&self, words: &[f64]) -> JsResult<J, f64> {
        self.cost(words)?.get(1).copied().ok_or_else(|| self.invalid_program())
    }

    fn invalid_program(&self) -> J::Error {
        self.js.error("TypeError", "invalid context token cost program")
    }
}

fn system_tokens(length: f64) -> f64 {
    (length / 4.0).ceil()
}

fn count(length: usize) -> f64 {
    // Program counts are bounded by JavaScript array limits.
    length as f64
}
