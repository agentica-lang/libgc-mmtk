//! Allocation, and MMTk's state of each thread: made by its first allocation, given back when the thread ends.

use std::cell::Cell;
use std::ptr::null_mut;

use mmtk::memory_manager;
use mmtk::util::{Address, ObjectReference, OpaquePointer, VMMutatorThread, VMThread};
use mmtk::{AllocationSemantics, Mutator};

use crate::vm::Gc;
use crate::{heap, limit, object};

thread_local! {
    static MUTATOR: Cell<*mut Mutator<Gc>> = const { Cell::new(null_mut()) };
    static UNBIND: Unbind = const { Unbind };
}

struct Unbind;

impl Drop for Unbind {
    fn drop(&mut self) {
        let mutator = MUTATOR.replace(null_mut());
        if !mutator.is_null() {
            // SAFETY: `bind` got the pointer from Box::into_raw, and the replace above took the only copy.
            let mut mutator = unsafe { Box::from_raw(mutator) };
            memory_manager::destroy_mutator(&mut mutator);
        }
    }
}

#[cold]
fn bind() -> *mut Mutator<Gc> {
    let thread = MUTATOR.with(|cell| OpaquePointer::from_address(Address::from_ref(cell)));
    let mutator =
        memory_manager::bind_mutator(&heap::get().mmtk, VMMutatorThread(VMThread(thread)));
    let mutator = Box::into_raw(mutator);
    MUTATOR.set(mutator);
    // This fails when the thread is ending and Unbind already ran: that mutator is never given back.
    let _ = UNBIND.try_with(|_| ());
    mutator
}

pub fn alloc(bytes: usize, pointer_free: bool) -> Option<ObjectReference> {
    let size = object::size_for(bytes)?;
    let mut mutator = MUTATOR.get();
    if mutator.is_null() {
        mutator = bind();
    }
    // SAFETY: only this thread has the pointer, `bind` made it, and it lives until the thread ends.
    let mutator = unsafe { &mut *mutator };
    let heap = heap::get();
    if size > heap.max_small_bytes {
        return limit::with_room_for_large(&heap.mmtk, size, || {
            take(mutator, size, pointer_free, AllocationSemantics::Los)
        })?;
    }
    if !limit::has_room_for_small(&heap.mmtk) {
        return None;
    }
    take(mutator, size, pointer_free, AllocationSemantics::Default)
}

fn take(
    mutator: &mut Mutator<Gc>,
    size: usize,
    pointer_free: bool,
    semantics: AllocationSemantics,
) -> Option<ObjectReference> {
    let start = memory_manager::alloc(
        mutator,
        size,
        object::ALIGNMENT,
        object::HEADER_BYTES,
        semantics,
    );
    if start.is_zero() {
        return None;
    }
    // SAFETY: MMTk just gave these `size` bytes to this call, and their payload is aligned as asked.
    let object = unsafe { object::init(start, size, pointer_free) };
    memory_manager::post_alloc(mutator, object, size, semantics);
    Some(object)
}
