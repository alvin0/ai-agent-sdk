//! JavaScript values and operations supplied by the Native and WASM bindings.
pub type JsResult<J, T = <J as Js>::Value> = Result<T, <J as Js>::Error>;
pub type WeakCallback<J> = std::rc::Rc<dyn Fn() -> JsResult<J, Option<<J as Js>::Value>>>;
pub type Pending<V> = (V, Box<dyn FnOnce(bool, V)>);
// Only noncapturing Rust entry points can be shared. The key is bounded by
// the statically compiled functions and their private operation names.
pub type Entry<J> = fn(J, [<J as Js>::Value; 3]) -> JsResult<J>;

type Member = (&'static str, &'static str);
mod cache;
mod copy;
pub use cache::{EntryCache, KeyMap, NameTable, SharedKey, Type, name_code};
pub trait Js: Copy + 'static {
    /// Standalone companions drive JS-backed tasks with Call and Sleep only.
    /// Exclude the Core provider, retry and HTTP implementations from those modules.
    const CALLBACK_TASKS_ONLY: bool = false;
    type Value: Clone + 'static;
    type Error: 'static;
    type Callback: 'static;
    fn model_body(self, feed: crate::provider_http::Feed) -> JsResult<Self>;
    fn member_diagnostic(self, install: Option<Self::Value>) -> Option<Self::Value>;
    fn call_labeled(self, target: &Self::Value, (key, label): Member, args: &[Self::Value]) -> JsResult<Self> {
        let method = self.get_static(target, key)?;
        self.invoke(&method, target, args)
            .or_else(|e| self.member_failure(&method, label, e))
    }
    fn opt_call_labeled(self, target: &Self::Value, member: Member, args: &[Self::Value]) -> JsResult<Self> {
        Ok(self
            .call_present(target, member, args)?
            .unwrap_or_else(|| self.undefined()))
    }
    /// Tell a method that is absent from one that returned undefined.
    fn call_present(
        self,
        target: &Self::Value,
        (key, label): Member,
        args: &[Self::Value],
    ) -> JsResult<Self, Option<Self::Value>> {
        let method = self.opt_get_static(target, key)?;
        if self.nullish(&method) {
            return Ok(None);
        }
        self.invoke(&method, target, args)
            .or_else(|e| self.member_failure(&method, label, e))
            .map(Some)
    }
    fn member_failure(self, method: &Self::Value, label: &str, error: Self::Error) -> JsResult<Self> {
        if self.type_of(method) == Type::Function {
            return Err(error);
        }
        let Some(diagnostic) = self.member_diagnostic(None) else {
            return Err(error);
        };
        // Only the failed, non-callable path needs a stable source label.
        let constructor = self.get_static(&diagnostic, "TypeError")?;
        let message = self.string(&format!("{label} is not a function"));
        Err(self.throw(self.construct(&constructor, &[message])?))
    }

    fn global(self) -> JsResult<Self>;
    fn undefined(self) -> Self::Value;
    fn null(self) -> Self::Value;
    fn boolean(self, value: bool) -> Self::Value;
    fn number(self, value: f64) -> Self::Value;
    fn string(self, value: &str) -> Self::Value;
    fn freeze_object(self, value: Self::Value) -> JsResult<Self> {
        self.call_static(&self.global_value("Object")?, "freeze", &[value])
    }
    fn object(self) -> JsResult<Self>;
    fn array(self, values: &[Self::Value]) -> JsResult<Self>;
    fn is_array(self, value: &Self::Value) -> JsResult<Self, bool> {
        Ok(self.truthy(&self.call(&self.global_value("Array")?, "isArray", std::slice::from_ref(value))?))
    }
    fn own_bytes(self, bytes: Vec<u8>) -> JsResult<Self>;
    fn copy_bytes(self, value: &Self::Value) -> JsResult<Self, Vec<u8>>;
    fn copy_effect_bytes(self, value: &Self::Value) -> JsResult<Self, Vec<u8>> {
        self.copy_bytes(value)
    }
    /// Read a name that Rust computed or a caller chose. Use the static form for
    /// a name from the source: its address identifies it without a text lookup.
    fn get(self, target: &Self::Value, key: &str) -> JsResult<Self>;
    fn get_static(self, target: &Self::Value, key: &'static str) -> JsResult<Self> {
        self.get(target, key)
    }
    fn get_object_static(self, target: &Self::Value, key: &'static str) -> JsResult<Self> {
        self.get_static(target, key)
    }
    /// Ordered reads from a known object. No enumeration, short-circuit on the
    /// first throwing getter. Carriers may borrow the receiver once for the group.
    fn read_slots<const N: usize>(
        self,
        object: &Self::Value,
        keys: [&'static str; N],
    ) -> JsResult<Self, [Self::Value; N]> {
        let mut values = std::array::from_fn(|_| self.undefined());
        for (slot, key) in values.iter_mut().zip(keys) {
            *slot = self.get_object_static(object, key)?;
        }
        Ok(values)
    }
    fn write_slot(self, target: &Self::Value, key: &'static str, value: &Self::Value) -> JsResult<Self, ()> {
        self.set_static(target, key, value)
    }
    /// Private trampoline slots must never resolve a prototype property.
    fn owns_slot(self, target: &Self::Value, key: &'static str) -> JsResult<Self, bool> {
        let object = self.global_value("Object")?;
        Ok(self.truthy(&self.call_static(&object, "hasOwn", &[target.clone(), self.string(key)])?))
    }
    fn has(self, target: &Self::Value, key: &str) -> JsResult<Self, bool>;
    fn indexed(self, target: &Self::Value, index: u32) -> JsResult<Self, Option<Self::Value>>;
    fn set(self, target: &Self::Value, key: &str, value: &Self::Value) -> JsResult<Self, ()>;
    fn set_static(self, target: &Self::Value, key: &'static str, value: &Self::Value) -> JsResult<Self, ()> {
        self.set(target, key, value)
    }
    fn bind_private(self, function: &Self::Value, args: &[Self::Value]) -> JsResult<Self>;
    fn invoke(self, function: &Self::Value, receiver: &Self::Value, args: &[Self::Value]) -> JsResult<Self>;
    /// Run work that an engine starts inside a call from the host. Its values end with it.
    fn nested<T>(self, work: impl FnOnce() -> T) -> T {
        work()
    }
    fn construct(self, function: &Self::Value, args: &[Self::Value]) -> JsResult<Self>;
    fn function(self, callback: impl Fn([Self::Value; 3]) -> JsResult<Self> + 'static) -> JsResult<Self>;
    fn variadic(
        self,
        data: &Self::Value,
        callback: impl Fn(Self, Self::Value, &[Self::Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self> {
        self.bind_slots(data, &[], callback)
    }

    fn bind_slots(
        self,
        data: &Self::Value,
        slots: &[Self::Value],
        callback: impl Fn(Self, Self::Value, &[Self::Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self> {
        self.bind_variadic(&self.variadic_target(callback)?, data, slots)
    }
    /// Reuse the target of a noncapturing callback. The key names it.
    fn bind_shared_slots(
        self,
        key: SharedKey,
        (data, slots): (&Self::Value, &[Self::Value]),
        callback: impl Fn(Self, Self::Value, &[Self::Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self> {
        let target = self.shared(key, || self.variadic_target(callback))?;
        self.bind_variadic(&target, data, slots)
    }
    /// A target takes the data, the bound slots and all call arguments.
    fn variadic_target(
        self,
        callback: impl Fn(Self, Self::Value, &[Self::Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self>;
    /// The engine owns the bound state, so it can collect a callback together
    /// with a state that refers to it.
    fn bind_variadic(self, target: &Self::Value, data: &Self::Value, slots: &[Self::Value]) -> JsResult<Self>;

    fn scoped_function(
        self,
        callback: impl Fn([Self::Value; 3]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self, (Self::Value, Self::Callback)>;
    fn function5(self, callback: impl Fn([Self::Value; 5]) -> JsResult<Self> + 'static) -> JsResult<Self>;
    fn truthy(self, value: &Self::Value) -> bool;
    fn equal(self, left: &Self::Value, right: &Self::Value) -> bool;
    fn type_of(self, value: &Self::Value) -> Type;
    fn is_instance(self, value: &Self::Value, constructor: &Self::Value) -> JsResult<Self, bool>;
    fn text(self, value: &Self::Value) -> Option<String>;
    fn utf8_bytes(self, value: &Self::Value) -> Option<f64> {
        self.text(value)
            .map(|text| u32::try_from(text.len()).map_or(f64::INFINITY, f64::from))
    }
    fn string_units(self, value: &Self::Value) -> Option<f64>;
    fn numeric(self, value: &Self::Value) -> Option<f64>;
    fn throw(self, value: Self::Value) -> Self::Error;
    fn caught(self, error: Self::Error) -> JsResult<Self>;

    fn call_static(self, target: &Self::Value, key: &'static str, args: &[Self::Value]) -> JsResult<Self> {
        self.call(target, key, args)
    }

    /// Keep one function for each key. The builder must not capture any state
    /// of the current call.
    fn shared(self, key: SharedKey, build: impl FnOnce() -> JsResult<Self>) -> JsResult<Self>;
    fn entry(self, name: &'static str, callback: Entry<Self>) -> JsResult<Self> {
        let build = || self.function(move |args| callback(self, args));
        self.shared((name, callback as usize), build)
    }

    fn pending(self) -> JsResult<Self, Option<Pending<Self::Value>>> {
        Ok(None)
    }

    // The adoption effect always receives a concrete result synchronously.
    // A binding may settle a local promise without rooting two functions.
    fn adopt_result(self, run: impl FnOnce() -> JsResult<Self>) -> JsResult<Self> {
        let (promise, completion) = super::promise::Completion::open(self)?;
        completion.finish(self, run());
        Ok(promise)
    }

    fn weak_callback(self, callback: &Self::Value) -> JsResult<Self, WeakCallback<Self>> {
        let handle = self.new_instance("WeakRef", std::slice::from_ref(callback))?;
        Ok(std::rc::Rc::new(move || {
            let value = self.call_static(&handle, "deref", &[])?;
            Ok((!self.is_undefined(&value)).then_some(value))
        }))
    }

    #[cfg(target_arch = "wasm32")]
    fn observe_once(self, value: Self::Value, resume: impl FnOnce(JsResult<Self>) + 'static) -> JsResult<Self, ()>;
    fn observe_promise(self, value: Self::Value, reactions: [Self::Value; 2]) -> JsResult<Self, ()> {
        let promise = self.call_static(&self.global_value("Promise")?, "resolve", &[value])?;
        self.call_static(&promise, "then", &reactions)?;
        Ok(())
    }

    fn call(self, target: &Self::Value, key: &str, args: &[Self::Value]) -> JsResult<Self> {
        let function = self.get(target, key)?;
        self.invoke(&function, target, args)
    }

    fn global_value(self, key: &'static str) -> JsResult<Self> {
        self.get_static(&self.global()?, key)
    }

    fn global_call(self, key: &'static str, args: &[Self::Value]) -> JsResult<Self> {
        self.call_static(&self.global()?, key, args)
    }

    fn new_instance(self, key: &'static str, args: &[Self::Value]) -> JsResult<Self> {
        self.construct(&self.global_value(key)?, args)
    }

    fn define(self, target: &Self::Value, key: &str, value: &Self::Value) -> JsResult<Self, ()>;
    fn record(self, fields: &[(&str, Self::Value)]) -> JsResult<Self> {
        let object = self.object()?;
        for (key, value) in fields {
            self.define(&object, key, value)?;
        }
        Ok(object)
    }
    fn record_static(self, fields: &[(&'static str, Self::Value)]) -> JsResult<Self> {
        self.record(fields)
    }

    /// Add own data fields to an SDK-owned record in one host operation.
    /// Use define for an object that a caller can freeze or replace.
    fn extend(self, target: &Self::Value, fields: &[(&'static str, Self::Value)]) -> JsResult<Self, ()>;

    fn copy_defined(self, target: &Self::Value, source: &Self::Value, keys: &[&str]) -> JsResult<Self, ()> {
        for key in keys {
            if !self.is_undefined(&self.get(source, key)?) {
                self.define(target, key, &self.get(source, key)?)?;
            }
        }
        Ok(())
    }

    fn descriptor(self, object: &Self::Value, key: &Self::Value) -> JsResult<Self> {
        self.call_static(
            &self.global_value("Object")?,
            "getOwnPropertyDescriptor",
            &[object.clone(), key.clone()],
        )
    }

    fn iterator_key(self, asynchronous: bool) -> JsResult<Self> {
        self.get_static(
            &self.global_value("Symbol")?,
            if asynchronous { "asyncIterator" } else { "iterator" },
        )
    }

    fn packet_json(self, key: &'static str, value: Self::Value) -> JsResult<Self> {
        self.call(&self.global_value("JSON")?, key, &[value])
    }

    fn stringify(self, value: Self::Value) -> JsResult<Self> {
        let json = self.packet_json("stringify", value)?;
        Ok(if self.is_undefined(&json) {
            self.string("null")
        } else {
            json
        })
    }

    fn parse(self, value: Self::Value) -> JsResult<Self> {
        self.packet_json("parse", value)
    }

    fn is_undefined(self, value: &Self::Value) -> bool {
        self.type_of(value) == Type::Undefined
    }

    fn nullish(self, value: &Self::Value) -> bool {
        matches!(self.type_of(value), Type::Undefined | Type::Null)
    }

    fn opt_get_static(self, target: &Self::Value, key: &'static str) -> JsResult<Self> {
        if self.nullish(target) {
            Ok(self.undefined())
        } else {
            self.get_static(target, key)
        }
    }

    fn opt_get(self, target: &Self::Value, key: &str) -> JsResult<Self> {
        if self.nullish(target) {
            Ok(self.undefined())
        } else {
            self.get(target, key)
        }
    }

    fn opt_call(self, target: &Self::Value, key: &'static str, args: &[Self::Value]) -> JsResult<Self> {
        self.opt_invoke(target, self.opt_get_static(target, key)?, args)
    }

    fn opt_invoke(self, target: &Self::Value, function: Self::Value, args: &[Self::Value]) -> JsResult<Self> {
        if self.nullish(&function) {
            Ok(self.undefined())
        } else {
            self.invoke(&function, target, args)
        }
    }

    /// Create an error whose class name Rust or a policy result supplies.
    fn named_error(self, class: &str, message: Self::Value) -> JsResult<Self> {
        self.construct(&self.get(&self.global()?, class)?, &[message])
    }

    fn error(self, class: &str, message: &str) -> Self::Error {
        match self.named_error(class, self.string(message)) {
            Ok(value) => self.throw(value),
            Err(error) => error,
        }
    }

    fn listen(self, signal: &Self::Value, callback: &Self::Value) -> JsResult<Self, ()> {
        self.opt_call(
            signal,
            "addEventListener",
            &[
                self.string("abort"),
                callback.clone(),
                self.record(&[("once", self.boolean(true))])?,
            ],
        )?;
        Ok(())
    }

    fn unlisten(self, signal: &Self::Value, callback: &Self::Value) -> JsResult<Self, ()> {
        self.opt_call(signal, "removeEventListener", &[self.string("abort"), callback.clone()])?;
        Ok(())
    }

    fn microtask(self, callback: &Self::Value) -> JsResult<Self, ()> {
        self.global_call("queueMicrotask", std::slice::from_ref(callback))?;
        Ok(())
    }

    fn timer(self, delay: f64, callback: &Self::Value) -> JsResult<Self> {
        self.global_call("setTimeout", &[callback.clone(), self.number(delay)])
    }

    fn clear_timer(self, timer: Self::Value) -> JsResult<Self, ()> {
        self.global_call("clearTimeout", &[timer])?;
        Ok(())
    }

    fn combine_abort_signals(self, signals: &[Self::Value]) -> JsResult<Self> {
        let owner = self.global_value("AbortSignal")?;
        let any = self.get(&owner, "any")?;
        if self.type_of(&any) != Type::Function {
            return Err(self.error("TypeError", "AbortSignal.any is not a function"));
        }
        self.invoke(&any, &owner, &[self.array(signals)?])
    }

    /// Copy the enumerable own fields of a source, as an object spread does.
    fn spread(self, target: &Self::Value, source: Self::Value) -> JsResult<Self, ()> {
        copy::spread(self, target, source)
    }

    /// Copy like `spread`, but do not read the named keys.
    fn copy_except(self, target: &Self::Value, source: &Self::Value, keys: &[&str]) -> JsResult<Self, ()> {
        copy::except(self, target, source, keys)
    }

    fn elements(self, array: &Self::Value) -> JsResult<Self, Vec<Self::Value>> {
        let length = self.get(array, "length")?;
        let mut index = 0_u32;
        let mut values = Vec::new();
        while f64::from(index) < self.numeric(&length).unwrap_or_default() {
            values.push(self.get(array, &index.to_string())?);
            index += 1;
        }
        Ok(values)
    }
}
