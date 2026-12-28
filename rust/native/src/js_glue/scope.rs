use super::{
    JsError, Node, Value, frames,
    property::{Key, Lookup},
};
use ai_agent_sdk_core::js_glue::{JsResult, Type};
use napi::{
    JsValue,
    bindgen_prelude::{Error, FunctionCallContext, Null, ToNapiValue, Unknown},
    sys,
};
use std::{
    cell::{Cell, OnceCell},
    ptr,
    rc::Rc,
};

pub(super) struct Root {
    pub(super) family: Cell<Option<&'static str>>,
    env: Node,
    handle: Cell<Handle>,
    kind: Cell<Option<Type>>,
    copied: OnceCell<Value>,
    borrowed: Cell<Option<sys::napi_value>>,
}

// A value starts as a handle owned by the active callback's handle scope. Only
// values still held when that callback returns are promoted to references.
#[derive(Clone, Copy)]
enum Handle {
    Local(sys::napi_value),
    Copied,
    Reference { reference: sys::napi_ref, boxed: bool },
}

impl Root {
    pub(super) const fn new(env: Node, raw: sys::napi_value, kind: Option<Type>) -> Self {
        Self {
            family: Cell::new(None),
            env,
            handle: Cell::new(Handle::Local(raw)),
            kind: Cell::new(kind),
            copied: OnceCell::new(),
            borrowed: Cell::new(None),
        }
    }

    /// Start a new value in a cell that `clear` has emptied.
    pub(super) fn reuse(&mut self, env: Node, raw: sys::napi_value, kind: Option<Type>) {
        self.env = env;
        self.handle.set(Handle::Local(raw));
        self.kind.set(kind);
        self.borrowed.set(None);
    }

    /// Empty a cell that no one else holds. False if it owns a reference,
    /// which only its destructor deletes.
    pub(super) fn clear(&mut self) -> bool {
        self.family.set(None);
        self.copied.take();
        !matches!(self.handle.get(), Handle::Reference { .. })
    }

    // A callback may pass a value straight through, e.g. as an argument to
    // another callback. Inspect its type only if Rust needs it or it escapes.
    pub(super) fn kind(&self) -> Type {
        if let Some(kind) = self.kind.get() {
            return kind;
        }
        let Handle::Local(raw) = self.handle.get() else {
            return Type::Other;
        };
        let value = unsafe { Unknown::from_raw_unchecked(self.env.0, raw) };
        let kind = match value.get_type() {
            Ok(napi::ValueType::Undefined) => Type::Undefined,
            Ok(napi::ValueType::Null) => Type::Null,
            Ok(napi::ValueType::Boolean) => Type::Boolean,
            Ok(napi::ValueType::Number) => Type::Number,
            Ok(napi::ValueType::String) => Type::String,
            Ok(napi::ValueType::Object) => Type::Object,
            Ok(napi::ValueType::Function) => Type::Function,
            _ => Type::Other,
        };
        self.kind.set(Some(kind));
        kind
    }

    /// False only when both types are already known and differ.
    pub(super) fn may_match(&self, other: &Self) -> bool {
        match (self.kind.get(), other.kind.get()) {
            (Some(left), Some(right)) => left == right,
            _ => true,
        }
    }

    // Node's primitive readers are non-coercing. Successful extraction
    // identifies the value, so subsequent probes and promotion reuse the
    // result without a separate typeof or a second copy.
    pub(super) fn number(&self) -> Option<f64> {
        if let Some(kind) = self.kind.get() {
            if kind != Type::Number {
                return None;
            }
            return match self.copied()? {
                Value::Number(number) => Some(*number),
                _ => None,
            };
        }
        let Handle::Local(raw) = self.handle.get() else {
            return None;
        };
        let mut number = 0.0;
        if unsafe { sys::napi_get_value_double(self.env.0, raw, &mut number) } != sys::Status::napi_ok {
            return None;
        }
        self.kind.set(Some(Type::Number));
        self.copied.get_or_init(|| Value::Number(number));
        Some(number)
    }

    pub(super) fn is_text(&self) -> bool {
        if let Some(kind) = self.kind.get() {
            return kind == Type::String;
        }
        let Handle::Local(raw) = self.handle.get() else {
            return false;
        };
        let Ok(copy) = self.env.short_ascii(raw) else {
            return false;
        };
        self.kind.set(Some(Type::String));
        if let Some(value) = copy {
            self.copied.get_or_init(|| value);
        }
        true
    }

    pub(super) fn copied(&self) -> Option<&Value> {
        if let Some(value) = self.copied.get() {
            return Some(value);
        }
        let Handle::Local(raw) = self.handle.get() else {
            return None;
        };
        let value = unsafe { Unknown::from_raw_unchecked(self.env.0, raw) };
        let copy = match self.kind() {
            Type::Undefined => Value::Undefined,
            Type::Null => Value::Null,
            Type::Boolean => Value::Boolean(unsafe { value.cast().ok()? }),
            Type::Number => Value::Number(unsafe { value.cast().ok()? }),
            Type::String => self.env.short_ascii(raw).ok()??,
            _ => return None,
        };
        Some(self.copied.get_or_init(|| copy))
    }

    pub(super) fn promote(&self) -> JsResult<Node, ()> {
        self.borrowed.set(None);
        if let Handle::Local(raw) = self.handle.get() {
            self.handle.set(if self.copied().is_some() {
                Handle::Copied
            } else {
                self.env.reference(raw, self.kind())?
            });
        }
        Ok(())
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        // Deleting an owned reference also works from a JavaScript finalizer.
        if let Handle::Reference { reference, .. } = self.handle.get() {
            unsafe { sys::napi_delete_reference(self.env.0, reference) };
        }
    }
}

/// One JavaScript-to-Rust callback. Values created inside it are scope-local
/// until the frame ends, when every value Rust still holds becomes a reference.
pub(super) struct Frame {
    open: bool,
}
impl Frame {
    fn close(&mut self) {
        if std::mem::replace(&mut self.open, false) {
            frames::close();
        }
    }
}
impl Drop for Frame {
    fn drop(&mut self) {
        self.close();
    }
}
impl Node {
    pub(super) fn enter(env: sys::napi_env) -> (Self, Frame) {
        let node = Self(env);
        let table = node.table();
        let drain = table.as_ref().is_some_and(|table| table.has_abandoned());
        frames::open(env, table);
        if drain {
            node.drain_abandoned();
        }
        (node, Frame { open: true })
    }

    /// The engine's own string for a private name, or None if it isn't stored.
    pub(super) fn cached_key(self, key: Key<'_>) -> JsResult<Self, Option<sys::napi_value>> {
        match frames::lookup(self.0, key) {
            None => Ok(None),
            Some(Lookup::Live(raw)) => Ok(Some(raw)),
            Some(Lookup::Stored(index, root)) => {
                let raw = self.raw_output(|out| unsafe { sys::napi_get_reference_value(self.0, root, out) })?;
                frames::keep(self.0, index, raw);
                Ok(Some(raw))
            }
            Some(Lookup::New(table)) => Ok(table.names.store(self, key.text())),
        }
    }

    fn reference(self, value: sys::napi_value, kind: Type) -> JsResult<Self, Handle> {
        let boxed = !matches!(kind, Type::Object | Type::Function);
        let target = if boxed {
            let env = self.env();
            let mut array = env.create_array(1)?;
            array.set(0, unsafe { Unknown::from_raw_unchecked(self.0, value) })?;
            array.to_unknown().raw()
        } else {
            value
        };
        let mut reference = ptr::null_mut();
        self.check(unsafe { sys::napi_create_reference(self.0, target, 1, &mut reference) })?;
        Ok(Handle::Reference { reference, boxed })
    }

    pub(super) fn root(self, value: Unknown<'_>) -> JsResult<Self> {
        self.local(value.raw(), None)
    }

    pub(super) fn local(self, raw: sys::napi_value, kind: Option<Type>) -> JsResult<Self> {
        let root = if let Some(root) = frames::root(self, raw, kind) {
            root
        } else {
            let root = Rc::new(Root::new(self, raw, kind));
            root.promote()?;
            root
        };
        Ok(Value::Root(root))
    }

    fn constant<const I: usize>(self, value: impl ToNapiValue) -> JsResult<Self, sys::napi_value> {
        if let Some(raw) = frames::with(self.0, |locals| locals.constants.get(I).copied().flatten()) {
            return Ok(raw);
        }
        let raw = self.primitive(value)?;
        frames::with(self.0, |locals| {
            *locals.constants.get_mut(I)? = Some(raw);
            Some(())
        });
        Ok(raw)
    }

    pub(super) fn raw(self, value: &Value) -> JsResult<Self, sys::napi_value> {
        let env = self.env();
        match value {
            Value::Undefined => self.constant::<0>(()),
            Value::Null => self.constant::<1>(Null),
            Value::Boolean(false) => self.constant::<2>(false),
            Value::Boolean(true) => self.constant::<3>(true),
            Value::Number(value) => self.primitive(*value),
            Value::Text(value) => Ok(env.create_string(value)?.value().value),
            Value::Root(root) => {
                let (reference, boxed) = match root.handle.get() {
                    Handle::Local(raw) => return Ok(raw),
                    Handle::Copied => {
                        return self.raw(
                            root.copied()
                                .ok_or_else(|| Error::from_reason("Missing copied value"))?,
                        );
                    }
                    Handle::Reference { reference, boxed } => (reference, boxed),
                };
                // A nested callback may also borrow the outer callback's
                // handle. Only its original frame clears it on return.
                if let Some(raw) = root.borrowed.get() {
                    return Ok(raw);
                }
                let mut raw = ptr::null_mut();
                self.check(unsafe { sys::napi_get_reference_value(self.0, reference, &mut raw) })?;
                if boxed {
                    let mut unboxed = ptr::null_mut();
                    self.check(unsafe { sys::napi_get_element(self.0, raw, 0, &mut unboxed) })?;
                    raw = unboxed;
                }
                if frames::track(root) {
                    root.borrowed.set(Some(raw));
                }
                Ok(raw)
            }
        }
    }

    pub(super) fn return_to_js(self, mut frame: Frame, result: JsResult<Self>) -> napi::Result<Unknown<'static>> {
        // Scope-local handles stay valid until this callback returns. Promote
        // retained values first: boxing cannot run with an exception pending.
        let result = result.and_then(|value| self.returned(&value));
        let thrown = match result {
            Ok(value) => {
                frame.close();
                return Ok(value);
            }
            Err(JsError::Engine(error)) => {
                frame.close();
                return Err(error);
            }
            Err(JsError::Thrown(value)) => self
                .returned(&value)
                .map_err(|_| Error::from_reason("Failed to return JS exception")),
        };
        frame.close();
        let env = self.env();
        let undefined = ().into_unknown(&env)?;
        env.throw(thrown?)?;
        Ok(unsafe { Unknown::from_raw_unchecked(self.0, undefined.raw()) })
    }
}

// A zero-count reference follows JS reachability. In particular, an
// abandoned await does not keep the Rust future and all its operands alive.
struct WeakFunction(Node, sys::napi_ref);

impl Drop for WeakFunction {
    fn drop(&mut self) {
        unsafe { sys::napi_delete_reference(self.0.0, self.1) };
    }
}
impl WeakFunction {
    fn get(&self) -> JsResult<Node, Option<Value>> {
        let mut raw = ptr::null_mut();
        let js = self.0;
        js.check(unsafe { sys::napi_get_reference_value(js.0, self.1, &mut raw) })?;
        if raw.is_null() {
            Ok(None)
        } else {
            js.local(raw, Some(Type::Function)).map(Some)
        }
    }
}

impl Node {
    pub(super) fn callback_argument(self, ctx: &FunctionCallContext<'_>, index: usize) -> JsResult<Self> {
        if index < ctx.length() {
            self.root(ctx.get(index)?)
        } else {
            Ok(Value::Undefined)
        }
    }

    pub(super) fn weak_function(
        self,
        callback: &Value,
    ) -> JsResult<Self, ai_agent_sdk_core::js_glue::WeakCallback<Self>> {
        let raw = self.raw(callback)?;
        let mut reference = ptr::null_mut();
        self.check(unsafe { sys::napi_create_reference(self.0, raw, 0, &mut reference) })?;
        let handle = WeakFunction(self, reference);
        Ok(Rc::new(move || handle.get()))
    }
}

pub(super) type Scoped = Rc<dyn Fn([Value; 3]) -> JsResult<Node>>;

/// A host task owns the callback. Keeping the function after the scope closes
/// must not keep the task's arguments alive through a native reference.
pub(super) fn scoped_function(js: Node, callback: Scoped) -> JsResult<Node, (Value, Scoped)> {
    use super::Js;
    let weak = Rc::downgrade(&callback);
    let method = js.function(move |args| {
        let run = weak
            .upgrade()
            .ok_or_else(|| js.error("Error", "Callback scope has ended"))?;
        run(args)
    })?;
    Ok((method, callback))
}
