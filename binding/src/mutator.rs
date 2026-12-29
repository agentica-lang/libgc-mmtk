//! Allocation, and MMTk's state of each thread: made by its first allocation, given back when the thread ends.

use std::cell::Cell;
use std::ptr::null_mut;

use mmtk::memory_manager;
use mmtk::util::alloc::{AllocationOptions, BumpPointer, ImmixAllocator};
use mmtk::util::{Address, ObjectReference, OpaquePointer, VMMutatorThread, VMThread};
use mmtk::{AllocationSemantics, Mutator, MutatorContext};

use crate::vm::Gc;
use crate::{heap, limit, mark, object, world};

const SMALL: AllocationSemantics = AllocationSemantics::Default;
/// Of MMTk's Immix.
const LINE: usize = 256;

thread_local! {
    static MUTATOR: Cell<*mut Mutator<Gc>> = const { Cell::new(null_mut()) };
    static UNBIND: Unbind = const { Unbind };
}

struct Unbind;

impl Drop for Unbind {
    fn drop(&mut self) {
        let mutator = MUTATOR.replace(null_mut());
        if !mutator.is_null() {
            // SAFETY: `bind` got the pointer from Box::into_raw, and the replace above took it from this thread. The
            // copy in world.rs is for the collections that this thread asks for, and it will ask for no more.
            let mut mutator = unsafe { Box::from_raw(mutator) };
            memory_manager::destroy_mutator(&mut mutator);
        }
    }
}

#[cold]
fn bind() -> *mut Mutator<Gc> {
    let heap = heap::get();
    let thread = MUTATOR.with(|cell| OpaquePointer::from_address(Address::from_ref(cell)));
    let large = limit::lock_large();
    let mutator = world::join(|| {
        Box::into_raw(memory_manager::bind_mutator(
            heap,
            VMMutatorThread(VMThread(thread)),
        ))
    });
    drop(large);
    MUTATOR.set(mutator);
    // This fails when the thread is ending and Unbind already ran: that mutator is never given back.
    let _ = UNBIND.try_with(|_| ());
    mutator
}

pub fn current() -> *mut Mutator<Gc> {
    let mutator = MUTATOR.get();
    if mutator.is_null() { bind() } else { mutator }
}

/// Collects now, if the program can be stopped.
pub fn collect() {
    // SAFETY: only this thread has the pointer until it stops, `bind` made it, and it lives until the thread ends.
    let thread = unsafe { &*current() }.get_tls();
    let heap = heap::get();
    if world::request(heap) {
        let done = heap.handle_user_collection_request(thread, true, true);
        assert!(done, "MMTk refused to collect");
    }
}

pub fn alloc(bytes: usize, pointer_free: bool) -> Option<ObjectReference> {
    let size = object::size_for(bytes)?;
    // SAFETY: only this thread has the pointer until it stops, `bind` made it, and it lives until the thread ends.
    let mutator = unsafe { &mut *current() };
    let (start, semantics) = if size > object::MAX_SMALL {
        let large = limit::lock_large();
        if !large.has_room(size) {
            return None;
        }
        mark::allocated_large(size);
        let semantics = AllocationSemantics::Los;
        let start = collecting(|| slow_alloc(mutator, size, semantics));
        (start?, semantics)
    } else {
        if !limit::has_room_for_small() {
            return None;
        }
        (alloc_small(mutator, size)?, SMALL)
    };
    // SAFETY: MMTk just gave these `size` bytes to this call, and their payload is aligned as asked.
    let object = unsafe { object::init(start, size, pointer_free) };
    memory_manager::post_alloc(mutator, object, size, semantics);
    Some(object)
}

/// Tries, collects and tries again. When that fails too there is one more collection, that gives nothing: MMTk has no
/// other way to refuse memory. Its own loop is not used, because it collects more times and looks only for an empty
/// block.
fn collecting(mut allocate: impl FnMut() -> Option<Address>) -> Option<Address> {
    for _ in 0..2 {
        let start = allocate();
        if start.is_some() || !world::stop_if_requested() {
            return start;
        }
    }
    None
}

/// None: MMTk asked for a collection, that has to run before anything else.
fn slow_alloc(
    mutator: &mut Mutator<Gc>,
    size: usize,
    semantics: AllocationSemantics,
) -> Option<Address> {
    let options = AllocationOptions {
        allow_overcommit: false,
        at_safepoint: false,
        allow_oom_call: false,
    };
    let start = memory_manager::alloc_with_options(
        mutator,
        size,
        object::ALIGNMENT,
        object::HEADER_BYTES,
        semantics,
        options,
    );
    (!start.is_zero()).then_some(start)
}

fn hole(mutator: &mut Mutator<Gc>) -> &mut BumpPointer {
    // SAFETY: heap.rs chose the plan Immix, where this is the allocator of these objects.
    let allocator = unsafe { mutator.allocator_impl_mut_for_semantic::<ImmixAllocator<Gc>>(SMALL) };
    &mut allocator.bump_pointer
}

/// `HEADER_BYTES` is also the most that the alignment takes.
fn fits(hole: &BumpPointer, size: usize) -> bool {
    hole.cursor + size + object::HEADER_BYTES <= hole.limit
}

fn alloc_small(mutator: &mut Mutator<Gc>, size: usize) -> Option<Address> {
    if fits(hole(mutator), size) {
        let (align, offset) = (object::ALIGNMENT, object::HEADER_BYTES);
        return Some(memory_manager::alloc(mutator, size, align, offset, SMALL));
    }
    if size + object::HEADER_BYTES <= LINE {
        return collecting(|| slow_alloc(mutator, size, SMALL));
    }
    collecting(|| alloc_in_hole(mutator, size))
}

/// MMTk puts objects of up to a line in the holes of the blocks in use, but larger ones only in empty blocks. As
/// nothing moves, many blocks have a hole and few are empty, so this looks first in some holes, and in all of them when
/// the heap has no room for one more block. A hole that is left behind serves nobody until the next collection.
fn alloc_in_hole(mutator: &mut Mutator<Gc>, size: usize) -> Option<Address> {
    let holes = if limit::has_room_for_block() {
        2
    } else {
        usize::MAX
    };
    for _ in 0..holes {
        let hole = hole(mutator);
        if fits(hole, size) {
            break;
        }
        // With no room left, the smallest object makes MMTk go to the next hole, or to an empty block when there is
        // none. Nothing marks that object, so its bytes are free again after a collection.
        hole.cursor = hole.limit;
        slow_alloc(mutator, object::ALIGNMENT, SMALL)?;
    }
    slow_alloc(mutator, size, SMALL)
}
