//! An object: one header word, then the bytes of the program. The program's pointer is MMTk's object reference.

use mmtk::util::copy::{CopySemantics, GCWorkerCopyContext};
use mmtk::util::{Address, ObjectReference};
use mmtk::vm::{
    ObjectModel, VMGlobalLogBitSpec, VMLocalForwardingBitsSpec, VMLocalForwardingPointerSpec,
    VMLocalLOSMarkNurserySpec, VMLocalMarkBitSpec,
};

use crate::vm::Gc;

pub const ALIGNMENT: usize = 16;
pub const HEADER_BYTES: usize = size_of::<usize>();

/// The header is the size of the whole object, a multiple of `ALIGNMENT`, with this in its low bits.
const POINTER_FREE: usize = 1;
const SIZE_MASK: usize = !(ALIGNMENT - 1);

/// One byte more than the header and the program need: a pointer to the end of an object is still inside it, as
/// in libgc, and an object of size 0 has an address of its own.
pub fn size_for(bytes: usize) -> Option<usize> {
    bytes
        .checked_add(HEADER_BYTES + 1)?
        .checked_next_multiple_of(ALIGNMENT)
}

/// # Safety
/// `start` begins `size` bytes that only the caller uses, and `start + HEADER_BYTES` is aligned to `ALIGNMENT`.
pub unsafe fn init(start: Address, size: usize, pointer_free: bool) -> ObjectReference {
    // SAFETY: the header is the first word of the caller's bytes, and it is aligned to a word.
    unsafe { start.store(size | if pointer_free { POINTER_FREE } else { 0 }) };
    // SAFETY: the address is inside the object, aligned and not null.
    unsafe { ObjectReference::from_raw_address_unchecked(start + HEADER_BYTES) }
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
        // SAFETY: `init` wrote the header of every object, and nothing changes it.
        let header = unsafe { Self::ref_to_header(object).load::<usize>() };
        header & SIZE_MASK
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
