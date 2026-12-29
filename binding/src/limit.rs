//! The limit of the heap. MMTk can only answer a full heap with a collection, so while there is none the binding
//! refuses the allocation itself.
//!
//! The heap can pass the limit by the last blocks of 32 KB that the threads took for small objects, and by the
//! metadata of the last large objects, about 1/64 of their size.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use mmtk::MMTK;
use mmtk::plan::Plan;
use mmtk::util::constants::BYTES_IN_PAGE;
use mmtk::util::heap::{GCTriggerPolicy, SpaceStats};
use mmtk::util::os::{OS, OSMemory};
use mmtk::vm::VMBinding;

use crate::vm::Gc;

/// 1 TB. MMTk reserves for each space twice the largest heap, when it starts, and has room for 2 TB.
const LARGEST_HEAP_PAGES: usize = (1 << 40) / BYTES_IN_PAGE;

static MAX_PAGES: AtomicUsize = AtomicUsize::new(0);
static FULL: AtomicBool = AtomicBool::new(false);

/// Pages of large objects that passed the check and that MMTk does not count yet.
static PENDING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static PENDING_HERE: Cell<usize> = const { Cell::new(0) };
}

pub fn set(bytes: usize) {
    let pages = bytes.div_ceil(BYTES_IN_PAGE).min(LARGEST_HEAP_PAGES);
    MAX_PAGES.store(pages, Ordering::Relaxed);
}

/// Without a limit it is the memory of the machine: MMTk ends the process when the system refuses it memory.
fn max_pages() -> usize {
    match MAX_PAGES.load(Ordering::Relaxed) {
        0 => {
            let machine = OS::get_system_total_memory().map_or(usize::MAX, |bytes| bytes as usize);
            let pages = (machine / BYTES_IN_PAGE).min(LARGEST_HEAP_PAGES);
            // A limit that another thread sets meanwhile stays.
            match MAX_PAGES.compare_exchange(0, pages, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => pages,
                Err(set) => set,
            }
        }
        pages => pages,
    }
}

/// For small objects it is enough to know that the last block went over the limit.
pub fn has_room_for_small(mmtk: &MMTK<Gc>) -> bool {
    if !FULL.load(Ordering::Relaxed) {
        return true;
    }
    let full = mmtk.get_plan().get_reserved_pages() > max_pages();
    FULL.store(full, Ordering::Relaxed);
    !full
}

/// Runs `alloc` if the object fits. Its pages are pending from the check until MMTk counts them (`Trigger`), so two
/// threads cannot take the same room.
pub fn with_room_for_large<T>(
    mmtk: &MMTK<Gc>,
    bytes: usize,
    alloc: impl FnOnce() -> T,
) -> Option<T> {
    // What MMTk asks for: it may have to move the start to align it.
    let pages = (bytes + Gc::MAX_ALIGNMENT - Gc::MIN_ALIGNMENT).div_ceil(BYTES_IN_PAGE);
    while !try_reserve(mmtk, pages)? {
        std::thread::yield_now();
    }
    let result = alloc();
    settle_pending();
    Some(result)
}

/// None: there is no room. False: there may be, when MMTk has counted the pending pages of other threads.
fn try_reserve(mmtk: &MMTK<Gc>, pages: usize) -> Option<bool> {
    static CHECK: Mutex<()> = Mutex::new(());
    let _guard = CHECK.lock().unwrap_or_else(PoisonError::into_inner);
    let max = max_pages();
    // Pending before reserved: pages that move from one to the other meanwhile count twice, never zero times.
    let pending = PENDING.load(Ordering::SeqCst);
    let wanted = mmtk.get_plan().get_reserved_pages() + pages;
    if wanted > max {
        return None;
    }
    let fits = wanted + pending <= max;
    if fits {
        PENDING_HERE.set(pages);
        PENDING.fetch_add(pages, Ordering::SeqCst);
    }
    Some(fits)
}

fn settle_pending() {
    PENDING.fetch_sub(PENDING_HERE.take(), Ordering::SeqCst);
}

/// MMTk asks it each time that a thread takes a block or a large object, when it has just counted its pages.
pub struct Trigger;

impl GCTriggerPolicy<Gc> for Trigger {
    fn is_gc_required(
        &self,
        _space_full: bool,
        _space: Option<SpaceStats<Gc>>,
        plan: &dyn Plan<VM = Gc>,
    ) -> bool {
        settle_pending();
        if self.is_heap_full(plan) {
            FULL.store(true, Ordering::Relaxed);
        }
        false
    }

    fn is_heap_full(&self, plan: &dyn Plan<VM = Gc>) -> bool {
        plan.get_reserved_pages() > max_pages()
    }

    fn get_current_heap_size_in_pages(&self) -> usize {
        max_pages()
    }

    /// Not the limit: MMTk fixes the addresses of its spaces with this once, and the limit can go up later.
    fn get_max_heap_size_in_pages(&self) -> usize {
        LARGEST_HEAP_PAGES
    }

    fn can_heap_size_grow(&self) -> bool {
        false
    }
}
