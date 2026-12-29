//! An object: one header word, then the bytes of the program. The program's pointer is MMTk's object reference.

use std::ops::Range;

use mmtk::plan::IMMIX_CONSTRAINTS;
use mmtk::util::copy::{CopySemantics, GCWorkerCopyContext};
use mmtk::util::{Address, ObjectReference};
use mmtk::vm::{
    ObjectModel, VMGlobalLogBitSpec, VMLocalForwardingBitsSpec, VMLocalForwardingPointerSpec,
    VMLocalLOSMarkNurserySpec, VMLocalMarkBitSpec,
};

use crate::vm::Gc;

pub const ALIGNMENT: usize = 16;
pub const HEADER_BYTES: usize = size_of::<usize>();

/// A larger object goes to MMTk's space of large objects.
pub const MAX_SMALL: usize = IMMIX_CONSTRAINTS.max_non_los_default_alloc_bytes;

/// The header is the size of the whole object, a multiple of `ALIGNMENT`, with this in its low bits.
const POINTER_FREE: usize = 1;
const SIZE_MASK: usize = !(ALIGNMENT - 1);

/// An object of size 0 also has a word, so an address of its own.
pub fn size_for(bytes: usize) -> Option<usize> {
    bytes
        .checked_add(HEADER_BYTES)?
        .checked_next_multiple_of(ALIGNMENT)
}

/// A pointer to the end of an object keeps it alive, as in libgc. That end can be the header of the next object, where
/// no pointer of the program goes: so an address in a header is taken as the last byte before it.
pub fn inside(address: usize) -> usize {
    address - (address / HEADER_BYTES) % (ALIGNMENT / HEADER_BYTES)
}

/// # Safety
/// `start` begins `size` bytes that only the caller uses, and `start + HEADER_BYTES` is aligned to `ALIGNMENT`.
pub unsafe fn init(start: Address, size: usize, pointer_free: bool) -> ObjectReference {
    // SAFETY: the header is the first word of the caller's bytes, and it is aligned to a word.
    unsafe { start.store(size | if pointer_free { POINTER_FREE } else { 0 }) };
    // SAFETY: the address is inside the object, aligned and not null.
    unsafe { ObjectReference::from_raw_address_unchecked(start + HEADER_BYTES) }
}

pub struct Layout {
    /// What the program can use, all of it.
    pub bytes: Range<Address>,
    pub pointer_free: bool,
}

pub fn layout(object: ObjectReference) -> Layout {
    // SAFETY: `init` wrote the header of every object, and nothing changes it.
    let header = unsafe { Model::ref_to_header(object).load::<usize>() };
    let start = object.to_raw_address();
    Layout {
        bytes: start..Model::ref_to_object_start(object) + (header & SIZE_MASK),
        pointer_free: header & POINTER_FREE != 0,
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
    const OBJECT_REF_OFFSET_LOWER_BOUND: isize = HEADER_BYTES as isize;

    fn get_current_size(object: ObjectReference) -> usize {
        layout(object).bytes.end - Self::ref_to_object_start(object)
    }

    fn ref_to_object_start(object: ObjectReference) -> Address {
        object.to_raw_address() - HEADER_BYTES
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
