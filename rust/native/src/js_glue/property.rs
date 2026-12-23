//! Bounded, per-environment property names. From Node-API 10 a reference can
//! keep a string alive. An older host creates the string for each use.
use super::{Node, frames::Frames, primordials::Table, sys};
use ai_agent_sdk_core::js_glue::{KeyMap, NameTable, name_code};
use std::{cell::RefCell, ffi::c_char, ptr, rc::Rc, sync::OnceLock};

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

/// The host reads this version before it registers the addon. Without it,
/// version 8 applies, and a reference can't hold a string.
#[unsafe(no_mangle)]
pub extern "C" fn node_api_module_get_api_version_v1() -> i32 {
    if key_creator().is_some() { 10 } else { 8 }
}

/// A property name. The address of a name from the source identifies it, so a
/// lookup doesn't read its text.
#[derive(Clone, Copy)]
pub(super) enum Key<'a> {
    Static(&'static str),
    Text(&'a str),
}

// The names of the addon lie together in its image. This one can be in the
// middle of them.
static ANCHOR: &str = "AI Agent SDK property names";
const RANGE: usize = 1 << 25;

impl<'a> Key<'a> {
    pub(super) const fn text(self) -> &'a str {
        match self {
            Self::Static(text) => text,
            Self::Text(text) => text,
        }
    }

    fn code(self) -> Option<u32> {
        let Self::Static(text) = self else { return None };
        name_code(text, (ANCHOR.as_ptr() as usize).wrapping_sub(RANGE / 2))
    }
}

// The binary limits the static names. A caller can choose the others.
const MAX_NAMES: usize = 2048;
const MAX_LENGTH: usize = 48;

#[derive(Clone, Copy)]
struct Stored(sys::napi_ref);

impl Default for Stored {
    fn default() -> Self {
        Self(ptr::null_mut())
    }
}

/// The strings that this environment keeps. It frees the references when it ends.
#[derive(Default)]
pub(super) struct Names {
    // A static name that isn't here uses the text table.
    addresses: NameTable<Stored>,
    texts: RefCell<KeyMap<Box<str>, Stored>>,
}

pub(super) enum Lookup {
    Stored(sys::napi_ref),
    New(Rc<Table>),
}

impl Frames {
    /// None if no callback of this environment is active or the name can't be stored.
    pub(super) fn lookup(&self, env: sys::napi_env, key: Key<'_>) -> Option<Lookup> {
        let table = self.active(env)?.table.as_ref()?;
        if let Some(Stored(root)) = table.names.find(key) {
            return Some(Lookup::Stored(root));
        }
        table.names.accepts(key.text()).then(|| Lookup::New(Rc::clone(table)))
    }
}

impl Names {
    fn find(&self, key: Key<'_>) -> Option<Stored> {
        let code = key.code();
        if let Some(root) = code.and_then(|code| self.addresses.get(code)) {
            return Some(root);
        }
        // The same name can occur at more than one address.
        let root = self.texts.borrow().get(key.text()).copied()?;
        if let Some(code) = code {
            self.addresses.insert(code, root);
        }
        Some(root)
    }

    fn accepts(&self, text: &str) -> bool {
        text.len() <= MAX_LENGTH && self.texts.borrow().len() < MAX_NAMES
    }

    /// Create the string of a new name and keep it. None if the host can't do that.
    pub(super) fn store(&self, js: Node, text: &str) -> Option<sys::napi_value> {
        let create = key_creator()?;
        let (mut value, mut root) = (ptr::null_mut(), ptr::null_mut());
        let stored = unsafe {
            create(js.0, text.as_ptr().cast(), text.len(), &mut value) == sys::Status::napi_ok
                && sys::napi_create_reference(js.0, value, 1, &mut root) == sys::Status::napi_ok
        };
        stored.then(|| {
            self.texts.borrow_mut().insert(text.into(), Stored(root));
            value
        })
    }
}
