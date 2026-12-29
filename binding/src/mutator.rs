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

/// Of the calling thread. It is not a reference, because MMTk's threads change the mutator during a collection.
#[derive(Clone, Copy)]
struct Mine(*mut Mutator<Gc>);

impl Mine {
    /// The reference must end before the thread stops for a collection.
    fn get(&mut self) -> &mut Mutator<Gc> {
        // SAFETY: `bind` made it, it lives until the thread ends, and only this thread uses it while it is not stopped.
        unsafe { &mut *self.0 }
    }
}

#[cold]
fn bind() -> Mine {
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
    // Not for the main thread: exit() would take its state away, and then run the functions of atexit.
    if !world::gcm_is_main_thread() {
        // This fails when the thread is ending and Unbind already ran: that mutator is never given back.
        let _ = UNBIND.try_with(|_| ());
    }
    Mine(mutator)
}

fn current() -> Mine {
    let mutator = MUTATOR.get();
    if mutator.is_null() {
        bind()
    } else {
        Mine(mutator)
    }
}

pub fn init() {
    current();
}

/// Collects now, if the program can be stopped.
pub fn collect() {
    let thread = current().get().get_tls();
    let heap = heap::get();
    if world::request(heap) {
        let done = heap.handle_user_collection_request(thread, true, true);
        assert!(done, "MMTk refused to collect");
    }
}

pub fn alloc(bytes: usize, pointer_free: bool) -> Option<ObjectReference> {
    let size = object::size_for(bytes)?;
    let mut mine = current();
    let (start, semantics) = if size > object::MAX_SMALL {
        (alloc_large(mine, size)?, AllocationSemantics::Los)
    } else {
        if !limit::has_room_for_small() {
            return None;
        }
        (alloc_small(mine, size)?, SMALL)
    };
    // SAFETY: MMTk just gave these `size` bytes to this call, and their payload is aligned as asked.
    let object = unsafe { object::init(start, size, pointer_free) };
    memory_manager::post_alloc(mine.get(), object, size, semantics);
    Some(object)
}

fn alloc_large(mine: Mine, size: usize) -> Option<Address> {
    limit::allocated(size);
    collect_if_due(mine);
    let large = limit::lock_large();
    if !large.can_have_room(size) {
        return None;
    }
    let start = collecting(
        || slow_alloc(mine, size, AllocationSemantics::Los),
        || large.has_room(size),
    )?;
    // After the collection that it may have started, which forgets the sizes of what it did not see.
    mark::allocated_large(size);
    Some(start)
}

fn collect_if_due(mut mine: Mine) {
    if limit::is_due() {
        memory_manager::gc_poll(heap::get(), mine.get().get_tls());
    }
}

/// Tries, collects, and tries again if there may be room. When that fails too there is one more collection, that gives
/// nothing: MMTk has no other way to refuse memory. Its own loop is not used, because it collects more times and looks
/// only for an empty block.
fn collecting(
    mut allocate: impl FnMut() -> Option<Address>,
    may_have_room: impl FnOnce() -> bool,
) -> Option<Address> {
    let start = allocate();
    if start.is_some() || !world::stop_if_requested() || !may_have_room() {
        return start;
    }
    let start = allocate();
    if start.is_none() {
        world::stop_if_requested();
    }
    start
}

/// None: MMTk asked for a collection, that has to run before anything else.
fn slow_alloc(mut mine: Mine, size: usize, semantics: AllocationSemantics) -> Option<Address> {
    let options = AllocationOptions {
        allow_overcommit: false,
        at_safepoint: false,
        allow_oom_call: false,
    };
    let start = memory_manager::alloc_with_options(
        mine.get(),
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

fn alloc_small(mut mine: Mine, size: usize) -> Option<Address> {
    if fits(hole(mine.get()), size) {
        let (align, offset) = (object::ALIGNMENT, object::HEADER_BYTES);
        let start = memory_manager::alloc(mine.get(), size, align, offset, SMALL);
        return Some(start);
    }
    collect_if_due(mine);
    let before = hole(mine.get()).limit;
    // There may always be a hole, and only MMTk knows.
    let may_have_room = || true;
    let start = if size + object::HEADER_BYTES <= LINE {
        collecting(|| slow_alloc(mine, size, SMALL), may_have_room)
    } else {
        collecting(|| alloc_in_hole(mine, size), may_have_room)
    };
    let hole = hole(mine.get());
    limit::allocated(if hole.limit == before {
        size
    } else {
        hole.limit - hole.cursor + size
    });
    start
}

/// MMTk puts objects of up to a line in the holes of the blocks in use, but larger ones only in empty blocks. As
/// nothing moves, many blocks have a hole and few are empty, so this looks first in some holes, and in all of them when
/// the heap has no room for one more block. A hole that is left behind serves nobody until the next collection.
fn alloc_in_hole(mut mine: Mine, size: usize) -> Option<Address> {
    let holes = if limit::has_room_for_block() {
        2
    } else {
        usize::MAX
    };
    for _ in 0..holes {
        let hole = hole(mine.get());
        if fits(hole, size) {
            break;
        }
        // With no room left, the smallest object makes MMTk go to the next hole, or to an empty block when there is
        // none. Nothing marks that object, so its bytes are free again after a collection.
        hole.cursor = hole.limit;
        slow_alloc(mine, object::ALIGNMENT, SMALL)?;
    }
    slow_alloc(mine, size, SMALL)
}
