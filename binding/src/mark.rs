//! Conservative marking: any word that holds an address inside an object keeps it alive.

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::cell::RefCell;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use mmtk::memory_manager;
use mmtk::util::heap::vm_layout::BYTES_IN_CHUNK;
use mmtk::util::{Address, ObjectReference, OpaquePointer, VMThread, VMWorkerThread};

use crate::bits::{ENDS, MARKS, OBJECTS, PENDING};
use crate::object::{self, LARGE, SMALL};
use crate::world;

/// Of one of MMTk's threads, and only that thread uses it.
#[derive(Default)]
pub struct Worker {
    found: Found,
    /// The objects that this thread has to read. Kept from one use to the next, for its memory.
    pending: RefCell<Vec<ObjectReference>>,
}

/// What a thread found alive in this collection. Others read it at the end.
#[derive(Default)]
#[repr(align(128))]
struct Found {
    with_pointers: AtomicUsize,
    pointer_free: AtomicUsize,
    largest: AtomicUsize,
}

// SAFETY: `pending` is only for the thread of the worker, and `found` is atomic.
unsafe impl Sync for Worker {}

static WORKERS: Mutex<Vec<&'static Worker>> = Mutex::new(Vec::new());

/// The size of the largest object: how far back the start of an object can be.
static LARGEST: AtomicUsize = AtomicUsize::new(0);

pub struct Live {
    pub with_pointers: usize,
    pub pointer_free: usize,
}

/// The identity that MMTk gives back to `scan`.
pub fn new_worker() -> VMWorkerThread {
    let worker: &'static Worker = Box::leak(Box::default());
    WORKERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(worker);
    VMWorkerThread(VMThread(OpaquePointer::from_address(Address::from_ref(
        worker,
    ))))
}

fn of(worker: VMWorkerThread) -> &'static Worker {
    let VMWorkerThread(VMThread(worker)) = worker;
    // SAFETY: `new_worker` made this identity from a reference that lives for ever.
    unsafe { worker.to_address().as_ref::<Worker>() }
}

/// The program has a new object of `size` bytes.
pub fn allocated_large(start: Address, size: usize) {
    LARGE.add(start.as_usize(), start.as_usize() + size);
    LARGEST.fetch_max(size, Ordering::Relaxed);
}

/// The program is going to put small objects here.
pub fn allocated_hole(start: Address) {
    if SMALL.has(start.as_usize()) {
        return;
    }
    let chunk = start.align_down(BYTES_IN_CHUNK).as_usize();
    // MMTk takes chunks in order, so no address of the span is without its bits. If not, they could not be read.
    assert!(
        SMALL.end() == 0 || SMALL.end() == chunk,
        "MMTk left a gap in the space of small objects"
    );
    SMALL.add(chunk, chunk + BYTES_IN_CHUNK);
}

/// At the end of a collection.
pub fn take_live() -> Live {
    let mut live = Live {
        with_pointers: 0,
        pointer_free: 0,
    };
    let mut largest = 0;
    for Worker { found, .. } in WORKERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
    {
        live.with_pointers += found.with_pointers.swap(0, Ordering::Relaxed);
        live.pointer_free += found.pointer_free.swap(0, Ordering::Relaxed);
        largest = largest.max(found.largest.swap(0, Ordering::Relaxed));
    }
    LARGEST.store(largest, Ordering::Relaxed);
    live
}

/// The object that `word` points to, or into, when it is not marked.
#[inline(always)]
fn find(word: usize) -> Option<ObjectReference> {
    if !SMALL.has(word) {
        return find_large(word);
    }
    let lowest = word.saturating_sub(object::MAX_SMALL).max(SMALL.start());
    // SAFETY: all of it is in SMALL, and where the bit of OBJECTS is set there is an object.
    unsafe {
        let start = OBJECTS.last_before(word, lowest)?;
        // Most words are the address of an object, and then its size does not matter.
        if MARKS.has(start) || (word != start && word - start >= ENDS.size_at(start)) {
            return None;
        }
        let start = Address::from_usize(start);
        Some(ObjectReference::from_raw_address_unchecked(start))
    }
}

#[cold]
fn find_large(word: usize) -> Option<ObjectReference> {
    // SAFETY: only an address to look up, never read.
    let address = unsafe { Address::from_usize(word) };
    let most = LARGEST.load(Ordering::Relaxed);
    memory_manager::find_object_from_internal_pointer(address, most)
        // MMTk also takes an address in the header, as the one of LARGE itself, that is in the static data.
        .filter(|object| address >= object.to_raw_address() && !object.is_reachable())
}

#[inline(always)]
fn each_word(range: Range<Address>, mut visit: impl FnMut(usize)) {
    let mut at = range.start.align_up(size_of::<usize>());
    while at + size_of::<usize>() <= range.end {
        // SAFETY: the callers give memory that is mapped, and the program is stopped. Volatile: the static data has also
        // what MMTk and libc change meanwhile, where any value is good.
        visit(unsafe { at.to_ptr::<usize>().read_volatile() });
        at += size_of::<usize>();
    }
}

/// A small object that stands for all the roots. It is the only root that MMTk gets, so that it calls `scan` when the marks
/// are ready, and the roots are read once and with no list of them.
static ROOTS: AtomicUsize = AtomicUsize::new(0);

pub fn set_roots(object: ObjectReference) {
    ROOTS.store(object.to_raw_address().as_usize(), Ordering::Relaxed);
}

pub fn roots() -> Option<ObjectReference> {
    // SAFETY: only `set_roots` writes it.
    let address = unsafe { Address::from_usize(ROOTS.load(Ordering::Relaxed)) };
    ObjectReference::from_raw_address(address)
}

/// How many objects a thread reads after one of MMTk's packets. The others that it finds are for any thread.
static READ_AHEAD: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn set_threads(threads: usize) {
    let ahead = if threads == 1 { usize::MAX } else { 4096 };
    READ_AHEAD.store(ahead, Ordering::Relaxed);
}

/// MMTk tells it of all the objects of a packet, and then calls `scan` for each one.
pub fn will_scan(worker: VMWorkerThread, object: ObjectReference) {
    // SAFETY: it is an object, so in a chunk of the heap.
    if unsafe { PENDING.take(object.to_raw_address().as_usize()) } {
        of(worker).pending.borrow_mut().push(object);
    }
}

/// Gives to `mark` the objects that `object` points to. MMTk calls it once for each live object.
///
/// The first of a packet reads all the packet, and also what those objects point to, and so on. MMTk makes packets of
/// all that it gets here, but only an object that has its bit in PENDING was not read yet.
pub fn scan(worker: VMWorkerThread, object: ObjectReference, mark: impl FnMut(ObjectReference)) {
    let worker = of(worker);
    count(worker, object);
    let mut pending = worker.pending.borrow_mut();
    let is_roots = roots() == Some(object);
    if pending.is_empty() && !is_roots {
        return;
    }
    let mut reader = Reader {
        ahead: READ_AHEAD.load(Ordering::Relaxed),
        pending: &mut pending,
        words: Near::default(),
        mark,
    };
    if is_roots {
        world::take_roots()
            .into_iter()
            .for_each(|root| reader.read(root));
    }
    reader.read_all();
}

struct Reader<'a, M> {
    pending: &'a mut Vec<ObjectReference>,
    /// How many more go to `pending`.
    ahead: usize,
    words: Near<usize>,
    mark: M,
}

impl<M: FnMut(ObjectReference)> Reader<'_, M> {
    fn read_all(&mut self) {
        let mut objects = Near::<ObjectReference>::default();
        loop {
            while let Some(object) = objects.next(|| self.pending.pop().inspect(prefetch_object)) {
                let start = object.to_raw_address();
                let layout = object::layout(object);
                if !layout.pointer_free {
                    self.read(start..start + layout.bytes);
                }
            }
            while let Some(word) = self.words.next(|| None) {
                self.found(word);
            }
            if self.pending.is_empty() {
                return;
            }
        }
    }

    #[inline(always)]
    fn read(&mut self, memory: Range<Address>) {
        each_word(memory, |word| {
            if SMALL.has(word) {
                OBJECTS.prefetch(word);
                MARKS.prefetch(word);
                ENDS.prefetch(word);
                if let Some(word) = self.words.swap(Some(word)) {
                    self.found(word);
                }
            } else if LARGE.has(word) {
                self.found(word);
            }
        });
    }

    /// Two threads can both find an object new: both read it, and MMTk takes it once.
    #[inline(always)]
    fn found(&mut self, word: usize) {
        let Some(object) = find(word) else {
            return;
        };
        let address = object.to_raw_address().as_usize();
        // SAFETY: it is an object, so in a chunk of the heap.
        if object::is_small(object) && unsafe { ENDS.has(address) } {
            // It holds no pointers.
        } else if self.ahead > 0 {
            self.ahead -= 1;
            self.pending.push(object);
        } else {
            // SAFETY: the same.
            unsafe { PENDING.set(address) };
        }
        (self.mark)(object);
    }
}

fn prefetch_object(object: &ObjectReference) {
    let start = object.to_raw_address();
    ENDS.prefetch(start.as_usize());
    // SAFETY: a prefetch is only a hint, with any address.
    unsafe {
        _mm_prefetch::<_MM_HINT_T0>(start.to_ptr());
        // The end of an object of 64 bytes, that can be in the next line.
        _mm_prefetch::<_MM_HINT_T0>((start + 48usize).to_ptr());
    }
}

/// The next things to look at. The processor brings them near while the marking does others.
struct Near<T> {
    all: [Option<T>; COUNT],
    at: usize,
}

const COUNT: usize = 8;

impl<T: Copy> Default for Near<T> {
    fn default() -> Self {
        Near {
            all: [None; COUNT],
            at: 0,
        }
    }
}

impl<T: Copy> Near<T> {
    #[inline(always)]
    fn swap(&mut self, new: Option<T>) -> Option<T> {
        self.at = (self.at + 1) % COUNT;
        std::mem::replace(&mut self.all[self.at], new)
    }

    #[inline(always)]
    fn next(&mut self, mut more: impl FnMut() -> Option<T>) -> Option<T> {
        // Once more than there are places: with none in use, the first one comes back in the last turn.
        for _ in 0..=COUNT {
            let oldest = self.swap(more());
            if oldest.is_some() {
                return oldest;
            }
        }
        None
    }
}

fn count(worker: &Worker, object: ObjectReference) {
    let add = |counter: &AtomicUsize, bytes| {
        counter.store(counter.load(Ordering::Relaxed) + bytes, Ordering::Relaxed);
    };
    let found = &worker.found;
    let layout = object::layout(object);
    if layout.pointer_free {
        add(&found.pointer_free, layout.bytes);
    } else {
        add(&found.with_pointers, layout.bytes);
    }
    if !object::is_small(object) {
        let largest = found.largest.load(Ordering::Relaxed);
        found.largest.store(
            largest.max(layout.bytes + object::ALIGNMENT),
            Ordering::Relaxed,
        );
    }
}
