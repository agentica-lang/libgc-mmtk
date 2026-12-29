use std::sync::OnceLock;

use mmtk::util::options::{GCTriggerSelector, PlanSelector};
use mmtk::{MMTK, MMTKBuilder, memory_manager};

use crate::vm::Gc;
use crate::{bits, mark};

static HEAP: OnceLock<&'static MMTK<Gc>> = OnceLock::new();

/// More of them shorten the pause of a large heap a little, for much more time of the processors and many more switches.
const THREADS: usize = 2;

pub fn get() -> &'static MMTK<Gc> {
    HEAP.get_or_init(|| {
        let mut builder = MMTKBuilder::new_no_env_vars();
        let options = &mut builder.options;
        let processors = std::thread::available_parallelism().map_or(1, usize::from);
        let known = options.plan.set(PlanSelector::Immix)
            && options.gc_trigger.set(GCTriggerSelector::Delegated)
            && options.threads.set(processors.min(THREADS))
            && options.no_finalizer.set(true)
            && options.no_reference_types.set(true)
            // Memory to move objects to, and none moves.
            && options.immix_defrag_headroom_percent.set(0);
        assert!(known, "MMTk refused its options");
        let heap: &'static MMTK<Gc> = Box::leak(memory_manager::mmtk_init(&builder));
        bits::init();
        mark::set_threads(memory_manager::num_of_workers(heap));
        heap
    })
}
