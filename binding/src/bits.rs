//! What is known of an object without reading it: tables at the side, with one bit for each 8 bytes of the heap.
//!
//! A line of 64 bytes of a table is about 4 KB of the heap, so marking finds most of what it needs near. A header in each
//! object is a miss of the caches for each one.
//!
//! OBJECTS and MARKS are MMTk's: where an object starts, and if it is alive. ENDS and PENDING are of the binding.

use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

use mmtk::util::Address;
use mmtk::util::metadata::vo_bit::vo_bit_side_metadata_addr;
use mmtk::vm::ObjectModel;

use crate::object::{ALIGNMENT, Model};

unsafe extern "C" {
    safe fn gcm_reserve(bytes: usize) -> *mut c_void;
}

const WORD: usize = size_of::<usize>();
/// The bytes of the heap for each byte of a table, and for each word.
const IN_BYTE: usize = WORD * 8;
const IN_WORD: usize = IN_BYTE * WORD;
/// Of an address of a program.
const ADDRESS_BITS: u32 = 47;

/// Where its bit for the address 0 would be. Each word of the table is `STEP` words after the last one.
pub struct Table<const STEP: usize>(AtomicUsize);

pub static OBJECTS: Table<1> = Table(AtomicUsize::new(0));
pub static MARKS: Table<1> = Table(AtomicUsize::new(0));
/// For small objects. As they are aligned to 16 bytes, the bit of the last 8 bytes of one says where it ends, and the
/// bit of the first 8 that it holds no pointers.
pub static ENDS: Table<2> = Table(AtomicUsize::new(0));
/// The object is marked, and its words are not read yet. In turns with ENDS, because who needs one needs the other.
pub static PENDING: Table<2> = Table(AtomicUsize::new(0));

/// After MMTk's own.
pub fn init() {
    let marks = Model::LOCAL_MARK_BIT_SPEC.as_spec().extract_side_spec();
    let ours = gcm_reserve((1 << ADDRESS_BITS) / IN_BYTE * 2);
    assert!(
        !ours.is_null(),
        "the system has no addresses for the tables of the heap"
    );
    OBJECTS.set_start(vo_bit_side_metadata_addr());
    MARKS.set_start(marks.get_starting_address());
    ENDS.set_start(Address::from_mut_ptr(ours));
    PENDING.set_start(Address::from_mut_ptr(ours) + WORD);
}

fn bit(address: usize) -> u32 {
    (address % IN_WORD / WORD) as u32
}

/// In all of them the address is in a chunk that MMTk gave: `world::SMALL` or `world::LARGE`.
impl<const STEP: usize> Table<STEP> {
    fn set_start(&self, start: Address) {
        self.0.store(start.as_usize(), Ordering::Relaxed);
    }

    fn start(&self) -> Address {
        // SAFETY: only an address.
        unsafe { Address::from_usize(self.0.load(Ordering::Relaxed)) }
    }

    #[inline(always)]
    fn at(&self, address: usize) -> Address {
        self.start() + address / IN_WORD * WORD * STEP
    }

    /// Asks the processor to bring the word near.
    #[inline(always)]
    pub fn prefetch(&self, address: usize) {
        // SAFETY: it is only a hint, with any address.
        unsafe { _mm_prefetch::<_MM_HINT_T0>(self.at(address).to_ptr()) };
    }

    /// # Safety
    /// `address` is in a chunk of the heap, and `init` ran.
    #[inline(always)]
    pub unsafe fn word(&self, address: usize) -> usize {
        let word = self.at(address);
        // SAFETY: MMTk maps the bits of a chunk with it, and the tables of the binding have all the addresses. All that
        // use a table while another thread can write it are atomic.
        unsafe { word.as_ref::<AtomicUsize>() }.load(Ordering::Relaxed)
    }

    /// # Safety
    /// As `word`.
    #[inline(always)]
    pub unsafe fn has(&self, address: usize) -> bool {
        // SAFETY: as the caller says.
        let word = unsafe { self.word(address) };
        word >> bit(address) & 1 != 0
    }

    fn byte(&self, address: usize) -> &'static AtomicU8 {
        // SAFETY: the callers are unsafe functions with the contract of `word`.
        unsafe { (self.at(address) + address / IN_BYTE % WORD).as_ref::<AtomicU8>() }
    }

    /// When no other thread writes a bit of these 64 bytes.
    ///
    /// # Safety
    /// As `word`.
    #[inline(always)]
    pub unsafe fn set_alone(&self, address: usize) {
        let byte = self.byte(address);
        byte.store(
            byte.load(Ordering::Relaxed) | 1 << (bit(address) % 8),
            Ordering::Relaxed,
        );
    }

    /// # Safety
    /// As `word`.
    pub unsafe fn set(&self, address: usize) {
        self.byte(address)
            .fetch_or(1 << (bit(address) % 8), Ordering::Relaxed);
    }

    /// True: it was set.
    ///
    /// # Safety
    /// As `word`.
    pub unsafe fn take(&self, address: usize) -> bool {
        let one = 1 << (bit(address) % 8);
        let byte = self.byte(address);
        byte.load(Ordering::Relaxed) & one != 0
            && byte.fetch_and(!one, Ordering::Relaxed) & one != 0
    }

    /// # Safety
    /// As `word` for all of `start..end`, and only the calling thread uses the lines of 256 bytes that it touches.
    pub unsafe fn clear(&self, start: Address, end: Address) {
        const LINE: usize = IN_BYTE * size_of::<u32>();
        for line in start.as_usize() / LINE..end.as_usize().div_ceil(LINE) {
            let address = line * LINE;
            let bits = self.at(address) + address / IN_BYTE % WORD;
            // SAFETY: as the caller says.
            unsafe { bits.as_ref::<AtomicU32>() }.store(0, Ordering::Relaxed);
        }
    }

    /// No bit of `start..start + bytes` is set. They are multiples of 512.
    ///
    /// # Safety
    /// As `word`, for all that range.
    pub unsafe fn is_clear(&self, start: usize, bytes: usize) -> bool {
        // SAFETY: as the caller says.
        (start..start + bytes)
            .step_by(IN_WORD)
            .all(|address| unsafe { self.word(address) } == 0)
    }

    /// The last bit set in `lowest..=address`, as the address that it stands for. It may find one a little before.
    ///
    /// # Safety
    /// As `word`, for all that range.
    #[inline(always)]
    pub unsafe fn last_before(&self, address: usize, lowest: usize) -> Option<usize> {
        // SAFETY: as the caller says.
        let mut word = unsafe { self.word(address) } & (usize::MAX >> (63 - bit(address)));
        let mut at = address - address % IN_WORD;
        while word == 0 {
            if at <= lowest {
                return None;
            }
            at -= IN_WORD;
            // SAFETY: as the caller says.
            word = unsafe { self.word(at) };
        }
        Some(at + word.ilog2() as usize * WORD)
    }
}

impl Table<2> {
    /// Of ENDS: the size of the small object at `start`.
    ///
    /// # Safety
    /// As `word`, and an object starts there.
    #[inline(always)]
    pub unsafe fn size_at(&self, start: usize) -> usize {
        // The bits of a first 8 bytes say something else.
        const LASTS: usize = usize::MAX / 3 * 2;
        // SAFETY: as the caller says.
        let mut word = unsafe { self.word(start) } & LASTS & (usize::MAX << bit(start));
        let mut at = start - start % IN_WORD;
        while word == 0 {
            at += IN_WORD;
            // SAFETY: the object has its end in the same block, so in the same chunk.
            word = unsafe { self.word(at) } & LASTS;
        }
        const { assert!(ALIGNMENT == 2 * WORD) };
        at + (word.trailing_zeros() as usize + 1) * WORD - start
    }
}
