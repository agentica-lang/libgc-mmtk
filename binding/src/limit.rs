//! The limit of the heap, and when to collect.
//!
//! While the program can be stopped (world.rs) MMTk asks for a collection instead of passing the limit, and
//! mutator.rs tries again after it. When it cannot be stopped MMTk always gives the memory, so the binding refuses it: then the heap
//! can pass the limit by the last blocks of 32 KB that the threads took for small objects.
//!
//! The limit counts what is in use, and the process can have more: see `heap_size`.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use mmtk::MMTK;
use mmtk::plan::Plan;
use mmtk::util::constants::BYTES_IN_PAGE;
use mmtk::util::heap::{GCTriggerPolicy, SpaceStats};
use mmtk::util::os::{OS, OSMemory};
use mmtk::vm::VMBinding;

use crate::vm::Gc;
use crate::{heap, mark, world};

/// 1 TB. MMTk reserves for each space twice the largest heap, when it starts, and has room for 2 TB.
const LARGEST_HEAP_PAGES: usize = (1 << 40) / BYTES_IN_PAGE;

/// The least that the heap grows between two collections: 4 MB.
const MIN_GROWTH_PAGES: usize = (4 << 20) / BYTES_IN_PAGE;
/// The most, with LIVE_GROWTH.
const MAX_BETWEEN: usize = 256 << 20;

/// See `GC_set_live_growth`.
static LIVE_GROWTH: AtomicUsize = AtomicUsize::new(0);

static MAX_PAGES: AtomicUsize = AtomicUsize::new(0);
static FULL: AtomicBool = AtomicBool::new(false);

/// The size of the heap that starts the next collection.
static COLLECT_AT: AtomicUsize = AtomicUsize::new(MIN_GROWTH_PAGES);
/// In COLLECT_AT, after a collection: the first allocation that takes pages, of any size, passes and sets it.
const NOT_YET: usize = usize::MAX;
/// How much the heap grows from there.
static GROWTH: AtomicUsize = AtomicUsize::new(MIN_GROWTH_PAGES);
/// The most pages that were in use at once for small objects, and for large ones.
static MOST_SMALL: AtomicUsize = AtomicUsize::new(0);
static MOST_LARGE: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// This thread has a `Large`.
    static LARGE_HERE: Cell<bool> = const { Cell::new(false) };
}

pub fn set(bytes: usize) {
    let pages = bytes.div_ceil(BYTES_IN_PAGE).min(LARGEST_HEAP_PAGES);
    MAX_PAGES.store(pages, Ordering::Relaxed);
}

pub fn set_live_growth(times: usize) {
    LIVE_GROWTH.store(times, Ordering::Relaxed);
}

/// How much the program allocates until the next collection. The rule of libgc is a third of what a collection has to
/// look at, where memory without pointers counts for little.
fn growth(live: &mark::Live) -> usize {
    match LIVE_GROWTH.load(Ordering::Relaxed) {
        0 => (2 * live.with_pointers + live.pointer_free / 4) / 3,
        times => (live.with_pointers + live.pointer_free)
            .saturating_mul(times)
            .min(MAX_BETWEEN),
    }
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

/// What the process has. MMTk keeps the memory that a collection frees, and what small objects free does not serve
/// large ones, nor the other way round: so it can be up to twice the limit.
pub fn heap_size() -> usize {
    (MOST_SMALL.load(Ordering::Relaxed) + MOST_LARGE.load(Ordering::Relaxed)) * BYTES_IN_PAGE
}

/// For small objects it is enough to know that the last block went over the limit.
pub fn has_room_for_small() -> bool {
    if !FULL.load(Ordering::Relaxed) {
        return true;
    }
    let full = !world::can_collect() && heap::get().get_plan().get_reserved_pages() > max_pages();
    FULL.store(full, Ordering::Relaxed);
    !full
}

/// Of 32 KB, where MMTk puts small objects.
pub fn has_room_for_block() -> bool {
    // 8, and each of its metadata tables can take one more. More than enough: then it looks in all the holes a little
    // early. With less, MMTk could refuse the block before all the holes were seen.
    const PAGES: usize = 16;
    heap::get().get_plan().get_reserved_pages() + PAGES <= max_pages()
}

/// One thread at a time looks for room and takes it. Also held when a thread joins, so that whether the program can be
/// stopped does not change in between.
pub struct Large(#[expect(dead_code)] MutexGuard<'static, ()>);

pub fn lock_large() -> Large {
    static LOCK: Mutex<()> = Mutex::new(());
    let guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    LARGE_HERE.set(true);
    Large(guard)
}

impl Drop for Large {
    fn drop(&mut self) {
        LARGE_HERE.set(false);
    }
}

impl Large {
    /// False: MMTk would refuse it for sure, with what is in use now.
    pub fn has_room(&self, bytes: usize) -> bool {
        heap::get().get_plan().get_reserved_pages() + Self::pages(bytes) <= max_pages()
    }

    /// False: no collection can make room for it.
    pub fn can_have_room(&self, bytes: usize) -> bool {
        Self::pages(bytes) <= max_pages() && (world::can_collect() || self.has_room(bytes))
    }

    /// What MMTk counts, or up to two pages less: it may have to move the start to align it, and there are 3 bits of
    /// metadata for each 8 bytes.
    fn pages(bytes: usize) -> usize {
        let pages = (bytes + Gc::MAX_ALIGNMENT - Gc::MIN_ALIGNMENT).div_ceil(BYTES_IN_PAGE);
        pages + pages / 64 + pages / 32
    }
}

/// MMTk asks it each time that a thread takes a block or a large object, when it has just counted its pages.
pub struct Trigger;

impl GCTriggerPolicy<Gc> for Trigger {
    fn is_gc_required(
        &self,
        space_full: bool,
        space: Option<SpaceStats<Gc>>,
        plan: &dyn Plan<VM = Gc>,
    ) -> bool {
        let reserved = plan.get_reserved_pages();
        let full = reserved > max_pages();
        let collect_at = COLLECT_AT.load(Ordering::Relaxed);
        let wanted = space_full || full || reserved > collect_at;
        if wanted && world::request(heap::get()) {
            return true;
        }
        if full {
            FULL.store(true, Ordering::Relaxed);
        }
        if collect_at == NOT_YET {
            COLLECT_AT.store(reserved + GROWTH.load(Ordering::Relaxed), Ordering::Relaxed);
        }
        if let Some(space) = space {
            let most = if LARGE_HERE.get() {
                &MOST_LARGE
            } else {
                &MOST_SMALL
            };
            most.fetch_max(space.reserved_pages(), Ordering::Relaxed);
        }
        false
    }

    fn on_gc_end(&self, _mmtk: &'static MMTK<Gc>) {
        let growth = growth(&mark::take_live()) / BYTES_IN_PAGE;
        GROWTH.store(growth.max(MIN_GROWTH_PAGES), Ordering::Relaxed);
        COLLECT_AT.store(NOT_YET, Ordering::Relaxed);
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
