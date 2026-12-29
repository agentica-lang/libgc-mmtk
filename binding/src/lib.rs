//! The MMTk binding: C objects without a type, found conservatively, that never move.

mod bits;
mod heap;
mod limit;
mod mark;
mod mutator;
mod object;
mod unused;
mod vm;
mod world;

use std::ffi::{c_uint, c_void};
use std::ptr::null_mut;

use mmtk::util::{Address, ObjectReference};

#[unsafe(no_mangle)]
pub extern "C" fn gcm_init() {
    mutator::init();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_alloc_fast(bytes: usize, pointer_free: bool) -> *mut c_void {
    to_c(mutator::alloc_fast(bytes, pointer_free))
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_alloc(bytes: usize, pointer_free: bool) -> *mut c_void {
    to_c(mutator::alloc(bytes, pointer_free))
}

fn to_c(object: Option<ObjectReference>) -> *mut c_void {
    object.map_or(null_mut(), |object| object.to_raw_address().to_mut_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_set_max_heap(bytes: usize) {
    limit::set(bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_set_live_growth(times: c_uint) {
    limit::set_live_growth(times as usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_collect() {
    mutator::collect();
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_heap_size() -> usize {
    limit::heap_size()
}

/// # Safety
/// `object` is what `gcm_alloc` returned, and it is still alive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gcm_size(object: *const c_void) -> usize {
    // SAFETY: the address of a live object is not null and is aligned.
    let object = unsafe { ObjectReference::from_raw_address_unchecked(Address::from_ptr(object)) };
    object::layout(object).bytes
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_add_root(start: *const c_void, end: *const c_void) {
    world::add_root(Address::from_ptr(start)..Address::from_ptr(end));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_wait_for_collection() {
    world::wait_for_collection();
}
