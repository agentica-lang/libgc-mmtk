//! What MMTk asks of a virtual machine. The functions of a collection are never called: no collection starts
//! (limit.rs), and MMTk has no worker threads.

use mmtk::Mutator;
use mmtk::util::alloc::AllocationError;
use mmtk::util::heap::GCTriggerPolicy;
use mmtk::util::{ObjectReference, VMMutatorThread, VMThread, VMWorkerThread};
use mmtk::vm::slot::{SimpleSlot, UnimplementedMemorySlice};
use mmtk::vm::{
    ActivePlan, Collection, GCThreadContext, ReferenceGlue, RootsWorkFactory, Scanning,
    SlotVisitor, VMBinding,
};

use crate::{limit, object};

const NO_COLLECTION: &str = "this version never collects";

#[derive(Default)]
pub struct Gc;

impl VMBinding for Gc {
    type VMObjectModel = object::Model;
    type VMScanning = Self;
    type VMCollection = Self;
    type VMActivePlan = Self;
    type VMReferenceGlue = Self;
    type VMSlot = SimpleSlot;
    type VMMemorySlice = UnimplementedMemorySlice;

    const MIN_ALIGNMENT: usize = object::HEADER_BYTES;
    const MAX_ALIGNMENT: usize = object::ALIGNMENT;
    const ALIGNMENT_VALUE: u8 = 0;
}

impl Collection<Gc> for Gc {
    fn create_gc_trigger() -> Box<dyn GCTriggerPolicy<Gc>> {
        Box::new(limit::Trigger)
    }

    /// MMTk cannot go on when the system refuses it memory. The other kind only refuses the allocation.
    fn out_of_memory(_thread: VMThread, kind: AllocationError) {
        if let AllocationError::MmapOutOfMemory = kind {
            eprintln!("libgc-mmtk: the system has no more memory for the heap");
            std::process::abort();
        }
    }

    fn stop_all_mutators<F>(_worker: VMWorkerThread, _visit: F)
    where
        F: FnMut(&'static mut Mutator<Gc>),
    {
        unreachable!("{NO_COLLECTION}")
    }

    fn resume_mutators(_worker: VMWorkerThread) {
        unreachable!("{NO_COLLECTION}")
    }

    fn block_for_gc(_thread: VMMutatorThread) {
        unreachable!("{NO_COLLECTION}")
    }

    fn spawn_gc_thread(_thread: VMThread, _context: GCThreadContext<Gc>) {
        unreachable!("{NO_COLLECTION}")
    }
}

impl ActivePlan<Gc> for Gc {
    fn is_mutator(_thread: VMThread) -> bool {
        true
    }

    fn mutator(_thread: VMMutatorThread) -> &'static mut Mutator<Gc> {
        unreachable!("{NO_COLLECTION}")
    }

    fn mutators<'a>() -> Box<dyn Iterator<Item = &'a mut Mutator<Gc>> + 'a> {
        unreachable!("{NO_COLLECTION}")
    }

    fn number_of_mutators() -> usize {
        unreachable!("{NO_COLLECTION}")
    }
}

impl Scanning<Gc> for Gc {
    fn scan_object<V: SlotVisitor<SimpleSlot>>(
        _worker: VMWorkerThread,
        _object: ObjectReference,
        _visitor: &mut V,
    ) {
        unreachable!("{NO_COLLECTION}")
    }

    fn notify_initial_thread_scan_complete(_partial: bool, _worker: VMWorkerThread) {
        unreachable!("{NO_COLLECTION}")
    }

    fn scan_roots_in_mutator_thread(
        _worker: VMWorkerThread,
        _mutator: &'static mut Mutator<Gc>,
        _factory: impl RootsWorkFactory<SimpleSlot>,
    ) {
        unreachable!("{NO_COLLECTION}")
    }

    fn scan_vm_specific_roots(
        _worker: VMWorkerThread,
        _factory: impl RootsWorkFactory<SimpleSlot>,
    ) {
        unreachable!("{NO_COLLECTION}")
    }

    fn supports_return_barrier() -> bool {
        false
    }

    fn prepare_for_roots_re_scanning() {
        unreachable!("{NO_COLLECTION}")
    }
}

impl ReferenceGlue<Gc> for Gc {
    type FinalizableType = ObjectReference;

    fn clear_referent(_reference: ObjectReference) {
        unreachable!("{NO_COLLECTION}")
    }

    fn get_referent(_reference: ObjectReference) -> Option<ObjectReference> {
        unreachable!("{NO_COLLECTION}")
    }

    fn set_referent(_reference: ObjectReference, _referent: ObjectReference) {
        unreachable!("{NO_COLLECTION}")
    }

    fn enqueue_references(_references: &[ObjectReference], _worker: VMWorkerThread) {
        unreachable!("{NO_COLLECTION}")
    }
}
