//! Validate in observable passes. An invalid index in the consumed prefix
//! takes precedence over a later iterator failure.
use crate::embedding::validation::valid_vector_indexes;
use crate::js_glue::{Js, JsResult, iterable::for_each};

struct Scan<J: Js> {
    js: J,
    batch: J::Value,
    error: J::Value,
    result: J::Value,
}

pub(super) fn validate<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let scan = Scan {
        js,
        batch: js.get_static(args, "1")?,
        error: js.get_static(args, "2")?,
        result: js.get_static(args, "3")?,
    };
    scan.indexes()?;
    scan.values()?;
    Ok(js.undefined())
}

impl<J: Js> Scan<J> {
    fn vectors(&self) -> JsResult<J> {
        self.js.get_static(&self.result, "vectors")
    }
    fn fail(&self, kind: &str, indexes: J::Value, sizes: Option<(J::Value, J::Value)>) -> JsResult<J, ()> {
        let js = self.js;
        let (seen, expected) = sizes.unwrap_or_else(|| (js.undefined(), js.undefined()));
        let args = js.array(&[
            js.undefined(),
            self.batch.clone(),
            self.error.clone(),
            js.string(kind),
            indexes,
            seen,
            expected,
        ])?;
        Err(js.throw(super::result_fault(js, &args)?))
    }
    fn indexes(&self) -> JsResult<J, ()> {
        let js = self.js;
        let items = || js.get_static(&self.batch, "items");
        let len = |v| js.get_static(&v, "length");
        let numeric = |v| js.numeric(&v).unwrap_or(f64::NAN);
        if numeric(len(self.vectors()?)?) != numeric(len(items()?)?) {
            let observed = js.global_call("String", &[len(self.vectors()?)?])?;
            let expected = js.global_call("String", &[len(items()?)?])?;
            return self.fail("count", js.undefined(), Some((observed, expected)));
        }
        let index = js.function(move |[item, _, _]| {
            Ok(js.number(js.numeric(&js.get_static(&item, "index")?).unwrap_or(f64::NAN)))
        })?;
        let expected = js.call_static(&js.global_value("Float64Array")?, "from", &[items()?, index])?;
        // N-API array access requires an ordinary Array. Float64Array.from
        // first consumes the input iterator before applying the index getter.
        let expected = js.call_static(&js.global_value("Array")?, "from", &[expected])?;
        let expected: Vec<_> = js.elements(&expected)?.into_iter().map(numeric).collect();
        let mut actual = Vec::new();
        let read = self.vectors().and_then(|vectors| {
            for_each(js, &vectors, |vector| {
                actual.push(numeric(js.get_static(&vector, "index")?));
                Ok(())
            })
        });
        if !valid_vector_indexes(&expected, &actual) {
            if let Err(error) = read {
                js.caught(error)?;
            }
            return self.fail("index", js.undefined(), None);
        }
        read
    }
    fn values(&self) -> JsResult<J, ()> {
        let js = self.js;
        let index = |vector: &J::Value| js.array(&[js.get_static(vector, "index")?]);
        for_each(js, &self.vectors()?, |vector| {
            if !js.is_array(&js.get_static(&vector, "values")?)? {
                return self.fail("array", index(&vector)?, None);
            }
            self.finite(&vector)
        })?;
        let width = js.get_static(&self.batch, "dimensions")?;
        if !js.is_undefined(&width) {
            for_each(js, &self.vectors()?, |v| self.width(&v, &width))?;
        }
        if js.equal(&js.get_static(&self.batch, "truncation")?, &js.string("reject")) {
            let truncated = js.function(move |[v, _, _]| {
                Ok(js.boolean(js.equal(&js.get_static(&v, "truncated")?, &js.boolean(true))))
            })?;
            let rows = js.call_static(&self.vectors()?, "filter", &[truncated])?;
            if js.truthy(&js.get_static(&rows, "length")?) {
                let get = js.function(move |[v, _, _]| js.get_static(&v, "index"))?;
                return self.fail("truncated", js.call_static(&rows, "map", &[get])?, None);
            }
        }
        Ok(())
    }
    fn finite(&self, vector: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        for_each(js, &js.get_static(vector, "values")?, |v| {
            if js.numeric(&v).is_some_and(f64::is_finite) {
                return Ok(());
            }
            self.fail("value", js.array(&[js.get_static(vector, "index")?])?, None)
        })
    }
    fn width(&self, v: &J::Value, width: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let length = || js.get_static(&js.get_static(v, "values")?, "length");
        if js.numeric(&length()?).unwrap_or(f64::NAN) != js.numeric(width).unwrap_or(f64::NAN) {
            let observed = js.global_call("String", &[length()?])?;
            return self.fail(
                "width",
                js.array(&[js.get_static(v, "index")?])?,
                Some((observed, width.clone())),
            );
        }
        Ok(())
    }
}
