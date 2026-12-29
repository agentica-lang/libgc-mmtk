//! What MMTk asks of a virtual machine.

use mmtk::Mutator;
use mmtk::memory_manager;
use mmtk::util::alloc::AllocationError;
use mmtk::util::heap::GCTriggerPolicy;
use mmtk::util::{ObjectReference, VMMutatorThread, VMThread, VMWorkerThread};
use mmtk::vm::slot::{SimpleSlot, UnimplementedMemorySlice};
use mmtk::vm::{
    ActivePlan, Collection, GCThreadContext, ObjectTracer, ReferenceGlue, RootsWorkFactory,
    Scanning, SlotVisitor, VMBinding,
};

use crate::{heap, limit, mark, object, world};

const NEVER_MOVES: &str = "objects do not move";
const NO_REFERENCES: &str = "MMTk knows of no weak reference or finalizer";

/// How many objects one of MMTk's threads takes at a time.
const ROOTS_IN_PACKET: usize = 4096;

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

    fn stop_all_mutators<F>(_worker: VMWorkerThread, mut visit: F)
    where
        F: FnMut(&'static mut Mutator<Gc>),
    {
        // SAFETY: its thread is stopped until `resume_mutators`, and MMTk uses it only until then.
        visit(unsafe { &mut *world::wait_until_stopped() });
    }

    fn resume_mutators(_worker: VMWorkerThread) {
        world::resume();
    }

    fn block_for_gc(_thread: VMMutatorThread) {
        world::stop();
    }

    fn spawn_gc_thread(_thread: VMThread, context: GCThreadContext<Gc>) {
        let GCThreadContext::Worker(worker) = context;
        world::start_thread(move || {
            memory_manager::start_worker(heap::get(), mark::new_worker(), worker);
        });
    }
}

impl ActivePlan<Gc> for Gc {
    fn is_mutator(_thread: VMThread) -> bool {
        true
    }

    fn mutator(_thread: VMMutatorThread) -> &'static mut Mutator<Gc> {
        // SAFETY: MMTk asks for it during a collection, with the thread stopped.
        unsafe { &mut *world::mutator() }
    }

    fn mutators<'a>() -> Box<dyn Iterator<Item = &'a mut Mutator<Gc>> + 'a> {
        Box::new(std::iter::once(Self::mutator(VMMutatorThread(
            VMThread::UNINITIALIZED,
        ))))
    }

    fn number_of_mutators() -> usize {
        1
    }
}

impl Scanning<Gc> for Gc {
    /// A slot would have to hold an object, and here it holds any address inside one.
    fn support_slot_enqueuing(_worker: VMWorkerThread, _object: ObjectReference) -> bool {
        false
    }

    fn scan_object<V: SlotVisitor<SimpleSlot>>(
        _worker: VMWorkerThread,
        _object: ObjectReference,
        _visitor: &mut V,
    ) {
        unreachable!("support_slot_enqueuing says no")
    }

    fn scan_object_and_trace_edges<T: ObjectTracer>(
        worker: VMWorkerThread,
        object: ObjectReference,
        tracer: &mut T,
    ) {
        mark::scan(worker, object, |found| {
            tracer.trace_object(found);
        });
    }

    fn notify_initial_thread_scan_complete(_partial: bool, _worker: VMWorkerThread) {}

    /// The stack is one more of the roots below.
    fn scan_roots_in_mutator_thread(
        _worker: VMWorkerThread,
        _mutator: &'static mut Mutator<Gc>,
        _factory: impl RootsWorkFactory<SimpleSlot>,
    ) {
    }

    fn scan_vm_specific_roots(
        _worker: VMWorkerThread,
        mut factory: impl RootsWorkFactory<SimpleSlot>,
    ) {
        let mut objects = Vec::new();
        for root in world::take_roots() {
            mark::scan_root(root, |object| {
                objects.push(object);
                if objects.len() == ROOTS_IN_PACKET {
                    factory.create_process_pinning_roots_work(std::mem::take(&mut objects));
                }
            });
        }
        factory.create_process_pinning_roots_work(objects);
    }

    fn supports_return_barrier() -> bool {
        false
    }

    fn prepare_for_roots_re_scanning() {
        unreachable!("{NEVER_MOVES}")
    }
}

impl ReferenceGlue<Gc> for Gc {
    type FinalizableType = ObjectReference;

    fn clear_referent(_reference: ObjectReference) {
        unreachable!("{NO_REFERENCES}")
    }

    fn get_referent(_reference: ObjectReference) -> Option<ObjectReference> {
        unreachable!("{NO_REFERENCES}")
    }

    fn set_referent(_reference: ObjectReference, _referent: ObjectReference) {
        unreachable!("{NO_REFERENCES}")
    }

    fn enqueue_references(_references: &[ObjectReference], _worker: VMWorkerThread) {
        unreachable!("{NO_REFERENCES}")
    }
}
