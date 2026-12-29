//! Conservative marking: any word that holds an address inside an object keeps it alive.

use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use mmtk::memory_manager;
use mmtk::util::{Address, ObjectReference, OpaquePointer, VMThread, VMWorkerThread};

use crate::object;

/// What one of MMTk's threads found alive in this collection. Only that thread writes it.
#[derive(Default)]
#[repr(align(128))]
pub struct Found {
    with_pointers: AtomicUsize,
    pointer_free: AtomicUsize,
    largest: AtomicUsize,
}

static FOUND: Mutex<Vec<&'static Found>> = Mutex::new(Vec::new());

/// The size of the largest object: how far back the start of an object can be.
static LARGEST: AtomicUsize = AtomicUsize::new(0);

pub struct Live {
    pub with_pointers: usize,
    pub pointer_free: usize,
}

/// The identity that MMTk gives back to `scan`.
pub fn new_worker() -> VMWorkerThread {
    let found: &'static Found = Box::leak(Box::default());
    FOUND
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(found);
    VMWorkerThread(VMThread(OpaquePointer::from_address(Address::from_ref(
        found,
    ))))
}

pub fn allocated_large(size: usize) {
    LARGEST.fetch_max(size, Ordering::Relaxed);
}

/// At the end of a collection.
pub fn take_live() -> Live {
    let mut live = Live {
        with_pointers: 0,
        pointer_free: 0,
    };
    let mut largest = 0;
    for found in FOUND.lock().unwrap_or_else(PoisonError::into_inner).iter() {
        live.with_pointers += found.with_pointers.swap(0, Ordering::Relaxed);
        live.pointer_free += found.pointer_free.swap(0, Ordering::Relaxed);
        largest = largest.max(found.largest.swap(0, Ordering::Relaxed));
    }
    LARGEST.store(largest, Ordering::Relaxed);
    live
}

fn find(word: usize) -> Option<ObjectReference> {
    // SAFETY: only an address to compare and to look up, never read.
    let address = unsafe { Address::from_usize(object::inside(word)) };
    if address < memory_manager::starting_heap_address()
        || address >= memory_manager::last_heap_address()
    {
        return None;
    }
    let distance = LARGEST.load(Ordering::Relaxed).max(object::MAX_SMALL);
    memory_manager::find_object_from_internal_pointer(address, distance)
}

fn each_object(range: Range<Address>, mut visit: impl FnMut(ObjectReference)) {
    let mut at = range.start.align_up(size_of::<usize>());
    while at + size_of::<usize>() <= range.end {
        // SAFETY: the callers give memory that is mapped, and the program is stopped. Volatile: the static data has also
        // what MMTk and libc change meanwhile, where any value is good.
        let word = unsafe { at.to_ptr::<usize>().read_volatile() };
        if let Some(object) = find(word) {
            visit(object);
        }
        at += size_of::<usize>();
    }
}

/// The objects that the memory of the program points to.
pub fn scan_root(root: Range<Address>, visit: impl FnMut(ObjectReference)) {
    each_object(root, visit);
}

/// Gives to `mark` the objects that `object` points to. MMTk calls it once for each live object.
///
/// It also gives what those point to, some steps ahead. MMTk makes one packet of work with all that it gets here, so
/// a long list would otherwise be one packet for each node, a microsecond each. The price is that an object seen ahead
/// is read twice.
pub fn scan(
    worker: VMWorkerThread,
    object: ObjectReference,
    mut mark: impl FnMut(ObjectReference),
) {
    const OBJECTS_AHEAD: usize = 1024;
    let layout = object::layout(object);
    count(worker, &layout);
    let mut ahead = Vec::new();
    let mut marked = 0;
    let mut next = Some(layout);
    while let Some(layout) = next {
        if !layout.pointer_free {
            each_object(layout.bytes, |found| {
                // Two threads can both find it not marked: MMTk takes it once.
                if !found.is_reachable() {
                    mark(found);
                    marked += 1;
                    if marked < OBJECTS_AHEAD {
                        ahead.push(object::layout(found));
                    }
                }
            });
        }
        next = ahead.pop();
    }
}

fn count(worker: VMWorkerThread, layout: &object::Layout) {
    let VMWorkerThread(VMThread(found)) = worker;
    // SAFETY: `new_worker` made this identity from a reference that lives for ever.
    let found = unsafe { found.to_address().as_ref::<Found>() };
    let size = layout.bytes.end - layout.bytes.start;
    let counter = if layout.pointer_free {
        &found.pointer_free
    } else {
        &found.with_pointers
    };
    counter.store(counter.load(Ordering::Relaxed) + size, Ordering::Relaxed);
    let largest = found.largest.load(Ordering::Relaxed);
    found.largest.store(largest.max(size), Ordering::Relaxed);
}
