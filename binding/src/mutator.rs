//! Allocation, and MMTk's state of each thread: made by its first allocation, given back when the thread ends.

use std::cell::Cell;
use std::ptr::null_mut;

use mmtk::memory_manager;
use mmtk::util::alloc::{AllocationOptions, BumpPointer, ImmixAllocator};
use mmtk::util::{Address, ObjectReference, OpaquePointer, VMMutatorThread, VMThread};
use mmtk::{AllocationSemantics, Mutator, MutatorContext};

use crate::bits::ENDS;
use crate::object::{BLOCK, LINE};
use crate::vm::Gc;
use crate::{heap, limit, mark, object, unused, world};

const SMALL: AllocationSemantics = AllocationSemantics::Default;

thread_local! {
    static MUTATOR: Cell<*mut Mutator<Gc>> = const { Cell::new(null_mut()) };
    /// In MUTATOR: the hole where it puts its next small object.
    static HOLE: Cell<*mut BumpPointer> = const { Cell::new(null_mut()) };
    static UNBIND: Unbind = const { Unbind };
}

struct Unbind;

impl Drop for Unbind {
    fn drop(&mut self) {
        HOLE.set(null_mut());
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
    // From `mutator` and not from the reference, which does not live as long.
    let offset = std::ptr::from_mut(hole(Mine(mutator).get())).addr() - mutator.addr();
    HOLE.set(mutator.wrapping_byte_add(offset).cast());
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
        limit::asked_by_program();
        let done = heap.handle_user_collection_request(thread, true, true);
        assert!(done, "MMTk refused to collect");
    }
}

/// None: there is no room at hand, or it is a large object, or the first of the thread.
#[inline(always)]
pub fn alloc_fast(bytes: usize, pointer_free: bool) -> Option<ObjectReference> {
    let hole = HOLE.get();
    if hole.is_null() {
        return None;
    }
    let size = object::small_size_for(bytes)?;
    // SAFETY: `bind` got it from MUTATOR, that lives until the thread ends, and only this thread uses it while it is not
    // stopped. MMTk's holes are zeroed, `took` cleared their ENDS, and all that goes there is a multiple of 16 bytes.
    unsafe {
        let start = (*hole).cursor;
        if start + size > (*hole).limit {
            return None;
        }
        (*hole).cursor = start + size;
        Some(object::init_small(start, size, pointer_free))
    }
}

pub fn alloc(bytes: usize, pointer_free: bool) -> Option<ObjectReference> {
    let mine = current();
    if mark::roots().is_none() {
        // SAFETY: as below.
        let object = alloc_small(mine, object::ALIGNMENT)
            .map(|start| unsafe { object::init_small(start, object::ALIGNMENT, true) });
        object.into_iter().for_each(mark::set_roots);
    }
    if let Some(size) = object::small_size_for(bytes) {
        if !limit::has_room_for_small() {
            return None;
        }
        let start = alloc_small(mine, size)?;
        // SAFETY: MMTk just gave these bytes to this call, and `took` cleared their ENDS.
        return Some(unsafe { object::init_small(start, size, pointer_free) });
    }
    let size = object::large_size_for(bytes)?;
    let start = alloc_large(mine, size)?;
    // SAFETY: MMTk just gave these bytes to this call.
    let object = unsafe { object::init_large(start, size, pointer_free) };
    unused::took_large(
        object.to_raw_address().as_usize(),
        (start + size).as_usize(),
    );
    memory_manager::post_alloc(current().get(), object, size, AllocationSemantics::Los);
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
    mark::allocated_large(start, size);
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
        0,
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

fn fits(hole: &BumpPointer, size: usize) -> bool {
    hole.cursor + size <= hole.limit
}

fn alloc_small(mut mine: Mine, size: usize) -> Option<Address> {
    if fits(hole(mine.get()), size) {
        return slow_alloc(mine, size, SMALL);
    }
    collect_if_due(mine);
    // There may always be a hole, and only MMTk knows.
    let may_have_room = || true;
    let start = if size <= LINE {
        collecting(|| slow_alloc(mine, size, SMALL), may_have_room)
    } else {
        collecting(|| alloc_in_hole(mine, size), may_have_room)
    }?;
    limit::allocated(took(start, size, hole(mine.get())));
    Some(start)
}

/// MMTk gave `start`, in a new hole or in a block for objects of more than a line. Returns how much more the program has.
fn took(start: Address, size: usize, hole: &BumpPointer) -> usize {
    mark::allocated_hole(start);
    if start.is_aligned_to(BLOCK) {
        unused::took_block(start.as_usize());
    }
    let end = if hole.cursor == start + size {
        hole.limit
    } else if start.is_aligned_to(BLOCK) {
        start + BLOCK
    } else {
        return 0;
    };
    // SAFETY: only this thread uses the hole or the block, which are whole lines, and nothing else is there yet.
    unsafe { ENDS.clear(start, end) };
    end - start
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
        let hole = self::hole(mine.get());
        if fits(hole, size) {
            break;
        }
        // With no room left, the smallest object makes MMTk go to the next hole, or to an empty block when there is
        // none. Nothing marks that object, so its bytes are free again after a collection.
        hole.cursor = hole.limit;
        let start = slow_alloc(mine, object::ALIGNMENT, SMALL)?;
        // The object may not fit here, and smaller ones that come later do.
        took(start, object::ALIGNMENT, self::hole(mine.get()));
    }
    slow_alloc(mine, size, SMALL)
}
