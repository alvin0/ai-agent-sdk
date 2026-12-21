//! Bounded, per-environment property names. Node-API 8 cannot root primitive
//! strings directly. One reference to a private array keeps them alive, and
//! local handles never escape the callback scope that read them.
use super::{Js, JsResult, Node, Value, sys};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    ffi::{CString, c_char},
    ptr,
    rc::Rc,
    sync::OnceLock,
};

type CreateKey = unsafe extern "C" fn(sys::napi_env, *const c_char, usize, *mut sys::napi_value) -> sys::napi_status;

fn key_creator() -> Option<CreateKey> {
    static CREATE: OnceLock<Option<CreateKey>> = OnceLock::new();
    *CREATE.get_or_init(|| {
        // Feature detect the optional Node-API 10 entry without increasing
        // the addon's minimum ABI. The host process outlives the addon.
        #[cfg(unix)]
        let host = libloading::os::unix::Library::this();
        #[cfg(windows)]
        let host = libloading::os::windows::Library::this().ok()?;
        unsafe {
            host.get::<CreateKey>(c"node_api_create_property_key_utf8".to_bytes_with_nul())
                .ok()
                .map(|f| *f)
        }
    })
}

#[derive(Default)]
pub(super) struct Names {
    slots: RefCell<HashMap<Box<str>, u32>>,
    array: OnceCell<Value>,
}

pub(super) struct Local {
    names: Option<Rc<Names>>,
    array: Option<sys::napi_value>,
    hot: [Option<(u32, sys::napi_value)>; 32],
}

pub(super) enum Lookup {
    Hit(sys::napi_value),
    Load(Rc<Names>, Option<sys::napi_value>, Option<u32>),
}

impl Local {
    pub(super) fn new(names: Option<Rc<Names>>) -> Self {
        Self {
            names,
            array: None,
            hot: [None; 32],
        }
    }

    pub(super) fn lookup(&self, key: &str) -> Option<Lookup> {
        let names = self.names.as_ref()?;
        let slots = names.slots.borrow();
        let slot = slots.get(key).copied();
        if let Some(id) = slot {
            if let Some(Some((tag, value))) = self.hot.get(id as usize % self.hot.len())
                && *tag == id
            {
                return Some(Lookup::Hit(*value));
            }
        } else if slots.len() >= 512 {
            return None;
        }
        Some(Lookup::Load(Rc::clone(names), self.array, slot))
    }

    pub(super) fn remember(&mut self, (array, id, value): (sys::napi_value, u32, sys::napi_value)) {
        self.array = Some(array);
        let index = id as usize % self.hot.len();
        if let Some(entry) = self.hot.get_mut(index) {
            *entry = Some((id, value));
        }
    }
}

impl Names {
    pub(super) fn load(
        &self,
        js: Node,
        key: &str,
        (array, slot): (Option<sys::napi_value>, Option<u32>),
    ) -> JsResult<Node, (sys::napi_value, u32, sys::napi_value)> {
        let array = if let Some(raw) = array {
            raw
        } else {
            if self.array.get().is_none() {
                let _ = self.array.set(js.array(&[])?);
            }
            js.raw(
                self.array
                    .get()
                    .ok_or_else(|| js.error("Error", "Missing property bank"))?,
            )?
        };
        if let Some(id) = slot {
            let value = js.raw_output(|out| unsafe { sys::napi_get_element(js.0, array, id, out) })?;
            return Ok((array, id, value));
        }
        let value = js.raw_output(|out| unsafe {
            match key_creator() {
                Some(create) => create(js.0, key.as_ptr().cast(), key.len(), out),
                None => sys::napi_create_string_utf8(
                    js.0,
                    key.as_ptr().cast(),
                    isize::try_from(key.len()).unwrap_or_default(),
                    out,
                ),
            }
        })?;
        let id = u32::try_from(self.slots.borrow().len()).unwrap_or_default();
        let index = CString::new(id.to_string()).map_err(|_| js.error("Error", "Invalid property index"))?;
        // Ordinary element attributes keep the private array on V8's fast
        // elements path. Define an own property to bypass inherited setters.
        // No JS code gets the array and a published slot is never replaced.
        use sys::PropertyAttributes as attr;
        let field = sys::napi_property_descriptor {
            utf8name: index.as_ptr(),
            name: ptr::null_mut(),
            method: None,
            getter: None,
            setter: None,
            value,
            attributes: attr::writable | attr::enumerable | attr::configurable,
            data: ptr::null_mut(),
        };
        js.check(unsafe { sys::napi_define_properties(js.0, array, 1, &field) })?;
        self.slots.borrow_mut().insert(key.into(), id);
        Ok((array, id, value))
    }
}
