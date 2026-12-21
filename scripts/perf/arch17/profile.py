"""Create a disposable instrumented workspace. Never write into the release source tree."""
from pathlib import Path
import shutil

out = Path('target/a17/profile')
out.mkdir(parents=True, exist_ok=True)
shutil.copy('Cargo.lock', out)
for crate in ['core', 'native', 'wasm']:
    root = Path('rust') / crate
    shutil.copytree(root / 'src', out / root / 'src', dirs_exist_ok=True)
    shutil.copy(root / 'Cargo.toml', out / root)
shutil.copy('rust/native/build.rs', out / 'rust/native')
manifest = Path('Cargo.toml').read_text().replace('"rust/host", ', '')
(out / 'Cargo.toml').write_text(manifest + '\n[profile.heapwasm]\ninherits = "wasm-release"\nstrip = "none"\n')
# No callback captures or allocations in the allocator itself. For Linux,
# write fixed-size records directly to a pre-opened fd. For wasm32 the host
# records raw events, without calling the module recursively.
allocator = r"""
#[allow(unsafe_code)]
mod heap17 {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static LIVE: AtomicUsize = AtomicUsize::new(0);
    struct Track;
    #[global_allocator]
    static HEAP: Track = Track;

    #[cfg(target_arch="wasm32")]
    #[wasm_bindgen::prelude::wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace=globalThis, js_name=heap17)]
        fn record(old:usize, ptr:usize, bytes:usize, live:usize);
    }
    #[cfg(not(target_arch="wasm32"))]
    #[inline(never)]
    fn record(old:usize, ptr:usize, bytes:usize, live:usize) {
        unsafe extern "C" {
            fn backtrace(buffer: *mut usize, size: i32) -> i32;
            fn write(fd:i32, buf:*const std::ffi::c_void, size:usize) -> isize;
        }
        let mut row = [0usize; 44];
        row[..4].copy_from_slice(&[old, ptr, bytes, live]);
        unsafe {
            if bytes >= 262144 || (16384..17408).contains(&bytes) { backtrace(row.as_mut_ptr().add(4), 40); }
            write(3, row.as_ptr().cast(), std::mem::size_of_val(&row));
        }
    }

    fn change(old:*mut u8, before:usize, ptr:*mut u8, after:usize) {
        let delta = after.wrapping_sub(before);
        let live = LIVE.fetch_add(delta,Relaxed).wrapping_add(delta);
        if before >= 8192 || after >= 8192 {
            record(old as usize, ptr as usize, after, live);
        }
    }
    // Each successful allocation delegates to System with the original
    // layout and pointer. A failed realloc retains the previous block.
    unsafe impl GlobalAlloc for Track {
        unsafe fn alloc(&self, l:Layout) -> *mut u8 {
            let p = unsafe { System.alloc(l) };
            if !p.is_null() {change(std::ptr::null_mut(),0,p,l.size())}
            p
        }
        unsafe fn alloc_zeroed(&self,l:Layout)->*mut u8 {
            let p = unsafe { System.alloc_zeroed(l) };
            if !p.is_null() {change(std::ptr::null_mut(),0,p,l.size())}
            p
        }
        unsafe fn dealloc(&self,p:*mut u8,l:Layout) {
            change(p,l.size(),std::ptr::null_mut(),0);
            unsafe {System.dealloc(p,l)}
        }
        unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {
            let next=unsafe {System.realloc(p,l,n)};
            if !next.is_null(){change(p,l.size(),next,n)}
            next
        }
    }
}
"""
for crate in ['native', 'wasm']:
    lib = out / 'rust' / crate / 'src/lib.rs'
    lib.write_text(lib.read_text().replace('#![forbid(unsafe_code)]', '') + allocator)

# Record only sizes, without materializing any event or queue again.
q = out / 'rust/core/src/run_engine/event_queue.rs'
q.write_text(q.read_text().replace('if total > self.limit.max_bytes {', '''
            #[cfg(not(target_arch="wasm32"))]
            if total > 1024*1024 {
                eprintln!("charge prev={} new={} total={} limit={} events={} attachment={}",
                    prior,encoded.len(),total,self.limit.max_bytes,events.len(),self.attached);
            }
            if total > self.limit.max_bytes {'''))
