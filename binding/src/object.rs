//! An object. The program's pointer is MMTk's object reference.
//!
//! A small one has no header: what is known of it is in `bits.rs`. A large one, that has pages of its own, has one.

use std::sync::atomic::{AtomicUsize, Ordering};

use mmtk::plan::IMMIX_CONSTRAINTS;
use mmtk::util::copy::{CopySemantics, GCWorkerCopyContext};
use mmtk::util::{Address, ObjectReference};
use mmtk::vm::{
    ObjectModel, VMGlobalLogBitSpec, VMLocalForwardingBitsSpec, VMLocalForwardingPointerSpec,
    VMLocalLOSMarkNurserySpec, VMLocalMarkBitSpec,
};

use crate::bits::{ENDS, OBJECTS};
use crate::vm::Gc;

pub const ALIGNMENT: usize = 16;
/// Of a large object.
const HEADER_BYTES: usize = ALIGNMENT;

/// A larger object goes to MMTk's space of large objects.
pub const MAX_SMALL: usize = IMMIX_CONSTRAINTS.max_non_los_default_alloc_bytes;
/// Of MMTk's Immix, which takes memory in blocks and uses it again in lines.
pub const BLOCK: usize = MAX_SMALL * 2;
pub const LINE: usize = 256;

/// Where all the objects of one kind are. A word outside is no pointer.
pub struct Span {
    start: AtomicUsize,
    end: AtomicUsize,
}

impl Span {
    const fn empty() -> Self {
        Self {
            start: AtomicUsize::new(usize::MAX),
            end: AtomicUsize::new(0),
        }
    }

    pub fn add(&self, start: usize, end: usize) {
        self.start.fetch_min(start, Ordering::Relaxed);
        self.end.fetch_max(end, Ordering::Relaxed);
    }

    pub fn start(&self) -> usize {
        self.start.load(Ordering::Relaxed)
    }

    pub fn end(&self) -> usize {
        self.end.load(Ordering::Relaxed)
    }

    #[inline(always)]
    pub fn has(&self, address: usize) -> bool {
        address >= self.start() && address < self.end()
    }
}

/// Only whole chunks that MMTk gave.
pub static SMALL: Span = Span::empty();
pub static LARGE: Span = Span::empty();

/// One byte more than the program needs, as in libgc: a pointer to the end of an object is still inside it, and an object
/// of size 0 has an address of its own.
#[inline(always)]
fn size_with_end(bytes: usize) -> Option<usize> {
    Some(bytes.checked_add(ALIGNMENT)? & !(ALIGNMENT - 1))
}

/// None: it is a large object.
#[inline(always)]
pub fn small_size_for(bytes: usize) -> Option<usize> {
    size_with_end(bytes).filter(|size| *size <= MAX_SMALL)
}

pub fn large_size_for(bytes: usize) -> Option<usize> {
    size_with_end(bytes)?.checked_add(HEADER_BYTES)
}

/// # Safety
/// `start` begins `size` bytes of a hole that only the caller uses, both are multiples of `ALIGNMENT`, and the hole is in
/// SMALL with its ENDS cleared.
#[inline(always)]
pub unsafe fn init_small(start: Address, size: usize, pointer_free: bool) -> ObjectReference {
    let address = start.as_usize();
    // SAFETY: as the caller says, and a hole is whole lines of 256 bytes, so no other thread writes these bytes.
    unsafe {
        ENDS.set_alone(address + size - size_of::<usize>());
        if pointer_free {
            ENDS.set_alone(address);
        }
        OBJECTS.set_alone(address);
        ObjectReference::from_raw_address_unchecked(start)
    }
}

/// The size of a large object with its header, and in the lowest bit whether it holds no pointers.
const POINTER_FREE: usize = 1;

/// # Safety
/// `start` begins `size` bytes that only the caller uses, and is aligned to `ALIGNMENT`.
pub unsafe fn init_large(start: Address, size: usize, pointer_free: bool) -> ObjectReference {
    // SAFETY: the header is the first word of the caller's bytes, and the object is after it, aligned and not null.
    unsafe {
        start.store(if pointer_free {
            size | POINTER_FREE
        } else {
            size
        });
        ObjectReference::from_raw_address_unchecked(start + HEADER_BYTES)
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    /// What the program can use of it.
    pub bytes: usize,
    pub pointer_free: bool,
}

#[inline(always)]
pub fn is_small(object: ObjectReference) -> bool {
    SMALL.has(object.to_raw_address().as_usize())
}

#[inline(always)]
pub fn layout(object: ObjectReference) -> Layout {
    let address = object.to_raw_address();
    if is_small(object) {
        // SAFETY: the object is in SMALL.
        unsafe {
            Layout {
                bytes: ENDS.size_at(address.as_usize()),
                pointer_free: ENDS.has(address.as_usize()),
            }
        }
    } else {
        // SAFETY: `init_large` wrote it, and nothing changes it.
        let header = unsafe { (address - HEADER_BYTES).load::<usize>() };
        Layout {
            bytes: (header & !POINTER_FREE) - HEADER_BYTES,
            pointer_free: header & POINTER_FREE != 0,
        }
    }
}

pub struct Model;

impl ObjectModel<Gc> for Model {
    const GLOBAL_LOG_BIT_SPEC: VMGlobalLogBitSpec = VMGlobalLogBitSpec::side_first();
    const LOCAL_MARK_BIT_SPEC: VMLocalMarkBitSpec = VMLocalMarkBitSpec::side_first();
    const LOCAL_LOS_MARK_NURSERY_SPEC: VMLocalLOSMarkNurserySpec =
        VMLocalLOSMarkNurserySpec::side_after(Self::LOCAL_MARK_BIT_SPEC.as_spec());
    // Only a plan that moves objects uses these two. On the side they would cost memory.
    const LOCAL_FORWARDING_POINTER_SPEC: VMLocalForwardingPointerSpec =
        VMLocalForwardingPointerSpec::in_header(0);
    const LOCAL_FORWARDING_BITS_SPEC: VMLocalForwardingBitsSpec =
        VMLocalForwardingBitsSpec::in_header(0);

    const NEED_VO_BITS_DURING_TRACING: bool = true;
    const OBJECT_REF_OFFSET_LOWER_BOUND: isize = 0;

    fn get_current_size(object: ObjectReference) -> usize {
        object.to_raw_address() + layout(object).bytes - Self::ref_to_object_start(object)
    }

    fn ref_to_object_start(object: ObjectReference) -> Address {
        if is_small(object) {
            object.to_raw_address()
        } else {
            object.to_raw_address() - HEADER_BYTES
        }
    }

    fn ref_to_header(object: ObjectReference) -> Address {
        Self::ref_to_object_start(object)
    }

    fn dump_object(object: ObjectReference) {
        eprintln!("{object}: {} bytes", Self::get_current_size(object));
    }

    fn get_type_descriptor(_object: ObjectReference) -> &'static [i8] {
        &[]
    }

    fn copy(
        _from: ObjectReference,
        _semantics: CopySemantics,
        _context: &mut GCWorkerCopyContext<Gc>,
    ) -> ObjectReference {
        unreachable!("objects do not move")
    }

    fn copy_to(_from: ObjectReference, _to: ObjectReference, _region: Address) -> Address {
        unreachable!("objects do not move")
    }

    fn get_reference_when_copied_to(_from: ObjectReference, _to: Address) -> ObjectReference {
        unreachable!("objects do not move")
    }

    fn get_size_when_copied(_object: ObjectReference) -> usize {
        unreachable!("objects do not move")
    }

    fn get_align_when_copied(_object: ObjectReference) -> usize {
        unreachable!("objects do not move")
    }

    fn get_align_offset_when_copied(_object: ObjectReference) -> usize {
        unreachable!("objects do not move")
    }
}
