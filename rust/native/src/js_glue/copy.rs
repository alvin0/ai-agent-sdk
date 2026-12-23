//! Own-field copies for an object spread.
use super::{Js, JsResult, Node, Value, raw::data_field, sys};

impl Node {
    /// `Object.assign` reads the source once. The null prototype keeps a
    /// "__proto__" field as data. One call then defines all copied fields.
    pub(super) fn copy_fields(self, target: &Value, source: Value) -> JsResult<Self, ()> {
        if self.nullish(&source) {
            return Ok(());
        }
        let object = self.global_value("Object")?;
        let copy = self.call_static(&object, "create", &[Value::Null])?;
        self.call_static(&object, "assign", &[copy.clone(), source])?;
        let copy = self.raw(&copy)?;
        let names = self.raw_output(|out| unsafe {
            sys::napi_get_all_property_names(
                self.0,
                copy,
                sys::KeyCollectionMode::own_only,
                sys::KeyFilter::all_properties,
                sys::KeyConversion::numbers_to_strings,
                out,
            )
        })?;
        let mut length = 0;
        self.check(unsafe { sys::napi_get_array_length(self.0, names, &mut length) })?;
        let mut fields = Vec::with_capacity(length as usize);
        for index in 0..length {
            let name = self.raw_output(|out| unsafe { sys::napi_get_element(self.0, names, index, out) })?;
            let value = self.raw_output(|out| unsafe { sys::napi_get_property(self.0, copy, name, out) })?;
            fields.push(data_field(name, value));
        }
        let target = self.raw(target)?;
        self.check(unsafe { sys::napi_define_properties(self.0, target, fields.len(), fields.as_ptr()) })
    }
}
