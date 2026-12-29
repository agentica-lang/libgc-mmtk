//! The limit of the heap. MMTk can only answer a full heap with a collection, so while there is none the binding
//! refuses the allocation itself.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mmtk::MMTK;
use mmtk::plan::Plan;
use mmtk::util::constants::BYTES_IN_PAGE;
use mmtk::util::heap::{GCTriggerPolicy, SpaceStats};
use mmtk::util::os::{OS, OSMemory};

use crate::vm::Gc;

static MAX_PAGES: AtomicUsize = AtomicUsize::new(0);
static FULL: AtomicBool = AtomicBool::new(false);

pub fn set(bytes: usize) {
    MAX_PAGES.store(bytes.div_ceil(BYTES_IN_PAGE), Ordering::Relaxed);
}

/// Without a limit it is the memory of the machine: MMTk ends the process when the system refuses it memory.
fn max_pages() -> usize {
    match MAX_PAGES.load(Ordering::Relaxed) {
        0 => {
            let machine = OS::get_system_total_memory().map_or(usize::MAX, |bytes| bytes as usize);
            let pages = machine / BYTES_IN_PAGE;
            // A limit that another thread sets meanwhile stays.
            match MAX_PAGES.compare_exchange(0, pages, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => pages,
                Err(set) => set,
            }
        }
        pages => pages,
    }
}

/// Small objects share blocks, so for them it is enough to know that the last block went over the limit.
pub fn has_room_for_small(mmtk: &MMTK<Gc>) -> bool {
    if !FULL.load(Ordering::Relaxed) {
        return true;
    }
    let full = mmtk.get_plan().get_reserved_pages() > max_pages();
    FULL.store(full, Ordering::Relaxed);
    !full
}

pub fn has_room_for_large(mmtk: &MMTK<Gc>, bytes: usize) -> bool {
    let pages = bytes.div_ceil(BYTES_IN_PAGE);
    mmtk.get_plan().get_reserved_pages().saturating_add(pages) <= max_pages()
}

/// MMTk asks it each time that a thread takes a block or a large object from the heap.
pub struct Trigger;

impl GCTriggerPolicy<Gc> for Trigger {
    fn is_gc_required(
        &self,
        _space_full: bool,
        _space: Option<SpaceStats<Gc>>,
        plan: &dyn Plan<VM = Gc>,
    ) -> bool {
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

    fn get_max_heap_size_in_pages(&self) -> usize {
        max_pages()
    }

    fn can_heap_size_grow(&self) -> bool {
        false
    }
}
