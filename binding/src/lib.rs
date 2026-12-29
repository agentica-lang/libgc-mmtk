//! The MMTk binding: C objects without a type, found conservatively, that never move.

mod heap;
mod limit;
mod mark;
mod mutator;
mod object;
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
pub extern "C" fn gcm_alloc(bytes: usize, pointer_free: bool) -> *mut c_void {
    mutator::alloc(bytes, pointer_free).map_or(null_mut(), |object| {
        object.to_raw_address().to_mut_ptr::<c_void>()
    })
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
    let bytes = object::layout(object).bytes;
    bytes.end - bytes.start
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_add_root(start: *const c_void, end: *const c_void) {
    world::add_root(Address::from_ptr(start)..Address::from_ptr(end));
}

#[unsafe(no_mangle)]
pub extern "C" fn gcm_wait_for_collection() {
    world::wait_for_collection();
}
