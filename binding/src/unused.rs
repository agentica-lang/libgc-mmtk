//! Gives memory back to the system, with the program stopped at the end of a collection.
//!
//! MMTk keeps the blocks and the pages that it frees, to give them again. Those that nobody used for some time go back to
//! the system. MMTk does not know, and need not: it zeroes all that it gives.
//!
//! To take a page back costs more than to write it, so a small heap that collects often must not lose what it is going
//! to use: the time is six collections, as in libgc, or more until the program allocated eight times what the process has.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ops::Range;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mmtk::util::constants::BYTES_IN_PAGE;

use crate::bits::OBJECTS;
use crate::object::{BLOCK, SMALL};

unsafe extern "C" {
    fn gcm_give_back(start: *mut c_void, bytes: usize);
}

/// How long something has to be free.
const WAIT: u16 = 6 * COLLECTION;
/// The longest that one collection counts.
const COLLECTION: u16 = 1000;
/// In `blocks`: the system has the memory.
const GIVEN: u16 = u16::MAX;

struct Unused {
    /// For how long each block of SMALL is free.
    blocks: Vec<u16>,
    /// The end of the pages of each large object, by its address.
    large: BTreeMap<usize, usize>,
    /// The pages that large objects left, by their address.
    left: BTreeMap<usize, Left>,
    /// The bytes that the system has not, at the end of the last collection.
    kept: usize,
}

#[derive(Clone, Copy)]
struct Left {
    end: usize,
    /// How long nothing was there.
    free_for: u16,
}

static UNUSED: Mutex<Unused> = Mutex::new(Unused {
    blocks: Vec::new(),
    large: BTreeMap::new(),
    left: BTreeMap::new(),
    kept: 0,
});

fn lock() -> MutexGuard<'static, Unused> {
    UNUSED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// MMTk gave a block with nothing in it.
pub fn took_block(start: usize) {
    if let Some(free_for) = lock().blocks.get_mut((start - SMALL.start()) / BLOCK) {
        *free_for = 0;
    }
}

/// There is a new large object at `address`, and `end` is after its last byte.
pub fn took_large(address: usize, end: usize) {
    let mut unused = lock();
    let start = address - address % BYTES_IN_PAGE;
    let end = end.next_multiple_of(BYTES_IN_PAGE);
    unused.large.insert(address, end);
    // From the last one that starts before `end`, until one that ends before `start`: they do not overlap.
    while let Some((&at, &left)) = unused.left.range(..end).next_back()
        && left.end > start
    {
        unused.left.remove(&at);
        if left.end > end {
            unused.left.insert(end, left);
        }
        if at < start {
            unused.left.insert(at, Left { end: start, ..left });
        }
    }
}

/// What the process has after giving some back.
pub struct Kept {
    pub small_pages: usize,
    pub large_pages: usize,
}

/// At the end of a collection, when MMTk has freed what is not marked. `allocated` is since the last one, and None when the
/// program asked for this one.
pub fn give_back(allocated: Option<usize>) -> Kept {
    let mut unused = lock();
    let longest = usize::from(COLLECTION);
    let time = allocated.map_or(longest, |bytes| {
        let enough = (unused.kept * 8).max(1);
        (bytes.saturating_mul(usize::from(WAIT)) / enough).min(longest)
    });
    let time = u16::try_from(time).unwrap_or(COLLECTION);
    let small = unused.give_blocks(time);
    let large = unused.give_large(time);
    unused.kept = small + large;
    Kept {
        small_pages: small / BYTES_IN_PAGE,
        large_pages: large / BYTES_IN_PAGE,
    }
}

impl Unused {
    fn give_blocks(&mut self, time: u16) -> usize {
        let first = SMALL.start();
        if SMALL.end() == 0 {
            return 0;
        }
        self.blocks.resize((SMALL.end() - first) / BLOCK, 0);
        let mut kept = 0;
        let mut to_give: Option<Range<usize>> = None;
        for (i, free_for) in self.blocks.iter_mut().enumerate() {
            let start = first + i * BLOCK;
            // SAFETY: the block is in SMALL.
            if !unsafe { OBJECTS.is_clear(start, BLOCK) } {
                *free_for = 0;
            } else if *free_for != GIVEN {
                *free_for += time;
            }
            if *free_for != GIVEN && *free_for >= WAIT {
                *free_for = GIVEN;
                match &mut to_give {
                    Some(pages) if pages.end == start => pages.end += BLOCK,
                    _ => {
                        to_give.take().into_iter().for_each(give);
                        to_give = Some(start..start + BLOCK);
                    }
                }
            }
            if *free_for != GIVEN {
                kept += BLOCK;
            }
        }
        to_give.into_iter().for_each(give);
        kept
    }

    fn give_large(&mut self, time: u16) -> usize {
        let mut kept = 0;
        self.left.retain(|&start, left| {
            left.free_for += time;
            let is_kept = left.free_for < WAIT;
            if is_kept {
                kept += left.end - start;
            } else {
                give(start..left.end);
            }
            is_kept
        });
        self.large.retain(|&address, &mut end| {
            let start = address - address % BYTES_IN_PAGE;
            kept += end - start;
            // SAFETY: MMTk has the chunk of the object, that it gave, and never lets it go.
            let is_alive = unsafe { OBJECTS.has(address) };
            if !is_alive {
                self.left.insert(
                    start,
                    Left {
                        end,
                        free_for: time,
                    },
                );
            }
            is_alive
        });
        kept
    }
}

fn give(pages: Range<usize>) {
    // SAFETY: MMTk has these pages, no object is there, and the program is stopped, so nobody uses them. MMTk zeroes
    // them before it gives them again, so it does not matter what they have then.
    unsafe {
        gcm_give_back(
            std::ptr::with_exposed_provenance_mut(pages.start),
            pages.len(),
        );
    }
}
