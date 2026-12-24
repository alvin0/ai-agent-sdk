//! State of the JavaScript callbacks that are active on this thread: property
//! keys, primitive registers, and the values that Rust can still hold when a
//! callback returns. Frames and value cells are reused between callbacks.
use super::{Node, Type, primordials::Table, property, scope::Root, sys};
use std::{cell::RefCell, process::abort, rc::Rc};

// Larger buffers go back to the allocator, so one big callback doesn't keep
// its memory for the rest of the thread.
const SPARE_ROOTS: usize = 1024;

/// One run of a callback: its place on the stack and a number that no other
/// run on this thread has. The default is never active.
#[derive(Clone, Copy, Default)]
pub(super) struct Activation {
    depth: usize,
    serial: u64,
}

pub(super) struct Locals {
    env: sys::napi_env,
    serial: u64,
    pub(super) table: Option<Rc<Table>>,
    pub(super) constants: [Option<sys::napi_value>; 4],
    roots: Vec<Rc<Root>>,
}

pub(super) struct Frames {
    stack: Vec<Locals>,
    depth: usize,
    serial: u64,
    spare: Vec<Rc<Root>>,
}

thread_local! {
    static FRAMES: RefCell<Frames> = const {
        RefCell::new(Frames {
            stack: Vec::new(),
            depth: 0,
            serial: 0,
            spare: Vec::new(),
        })
    };
}

impl Frames {
    fn open(&mut self, env: sys::napi_env, table: Option<Rc<Table>>) {
        // The handles of the outer callback stay valid until this one returns.
        let constants = self.active(env).map_or_else(Default::default, |outer| outer.constants);
        self.serial += 1;
        let serial = self.serial;
        if let Some(locals) = self.stack.get_mut(self.depth) {
            locals.env = env;
            locals.serial = serial;
            locals.table = table;
            locals.constants = constants;
        } else {
            self.stack.push(Locals {
                env,
                serial,
                table,
                constants,
                roots: Vec::new(),
            });
        }
        self.depth += 1;
    }

    fn top(&mut self) -> Option<&mut Locals> {
        self.stack.get_mut(self.depth.checked_sub(1)?)
    }

    pub(super) fn active(&self, env: sys::napi_env) -> Option<&Locals> {
        self.stack
            .get(self.depth.checked_sub(1)?)
            .filter(|locals| locals.env == env)
    }

    pub(super) fn activation(&self) -> Activation {
        Activation {
            depth: self.depth,
            serial: self.serial_at(self.depth),
        }
    }

    pub(super) fn runs(&self, activation: Activation) -> bool {
        activation.serial != 0
            && activation.depth <= self.depth
            && self.serial_at(activation.depth) == activation.serial
    }

    fn serial_at(&self, depth: usize) -> u64 {
        let locals = depth.checked_sub(1).and_then(|index| self.stack.get(index));
        locals.map_or(0, |locals| locals.serial)
    }

    // The table belongs to the environment. Never keep it past the callback.
    fn close(&mut self) -> Option<Vec<Rc<Root>>> {
        let locals = self.top()?;
        locals.table = None;
        let roots = std::mem::take(&mut locals.roots);
        self.depth -= 1;
        Some(roots)
    }

    fn recycle(&mut self, mut roots: Vec<Rc<Root>>) {
        for mut root in roots.drain(..) {
            if self.spare.len() < SPARE_ROOTS && Rc::get_mut(&mut root).is_some_and(Root::clear) {
                self.spare.push(root);
            }
        }
        if roots.capacity() <= SPARE_ROOTS
            && let Some(locals) = self.stack.get_mut(self.depth)
        {
            locals.roots = roots;
        }
    }
}

pub(super) fn open(env: sys::napi_env, table: Option<Rc<Table>>) {
    FRAMES.with_borrow_mut(|frames| frames.open(env, table));
}

/// End the active callback. Every value that Rust still holds becomes a reference.
pub(super) fn close() {
    let roots = FRAMES.with_borrow_mut(Frames::close).unwrap_or_else(|| abort());
    for root in roots.iter().filter(|root| Rc::strong_count(root) > 1) {
        root.promote().unwrap_or_else(|_| abort());
    }
    FRAMES.with_borrow_mut(|frames| frames.recycle(roots));
}

/// Use the state of the active callback if it belongs to this environment.
pub(super) fn with<T>(env: sys::napi_env, action: impl FnOnce(&mut Locals) -> Option<T>) -> Option<T> {
    FRAMES.with_borrow_mut(|frames| frames.top().filter(|locals| locals.env == env).and_then(action))
}

pub(super) fn lookup(env: sys::napi_env, key: property::Key<'_>) -> Option<property::Lookup> {
    FRAMES.with_borrow(|frames| frames.lookup(env, key))
}

pub(super) fn keep(env: sys::napi_env, index: u32, raw: sys::napi_value) {
    FRAMES.with_borrow(|frames| frames.keep(env, index, raw));
}

/// Create a value owned by the active callback. None outside a callback.
pub(super) fn root(js: Node, raw: sys::napi_value, kind: Option<Type>) -> Option<Rc<Root>> {
    FRAMES.with_borrow_mut(|frames| {
        let spare = frames.spare.pop();
        let locals = frames.top()?;
        let root = match spare {
            Some(mut root) => {
                Rc::get_mut(&mut root)?.reuse(js, raw, kind);
                root
            }
            None => Rc::new(Root::new(js, raw, kind)),
        };
        locals.roots.push(Rc::clone(&root));
        Some(root)
    })
}

/// Let the active callback clear a borrowed handle when it returns.
pub(super) fn track(root: &Rc<Root>) -> bool {
    FRAMES.with_borrow_mut(|frames| frames.top().map(|locals| locals.roots.push(Rc::clone(root))).is_some())
}
