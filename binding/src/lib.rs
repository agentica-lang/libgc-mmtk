//! The MMTk binding: C objects without a type, found conservatively, that never move.

mod heap;
mod limit;
mod mutator;
mod object;
mod vm;

use std::ffi::c_void;
use std::ptr::null_mut;

#[unsafe(no_mangle)]
pub extern "C" fn gcm_init() {
    heap::get();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_alloc(bytes: usize, pointer_free: bool) -> *mut c_void {
    mutator::alloc(bytes, pointer_free).map_or(null_mut(), |object| {
        object.to_raw_address().to_mut_ptr::<c_void>()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_set_max_heap(bytes: usize) {
    limit::set(bytes);
}
