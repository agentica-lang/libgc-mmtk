use std::sync::OnceLock;

use mmtk::util::options::{GCTriggerSelector, PlanSelector};
use mmtk::{MMTK, MMTKBuilder, memory_manager};

use crate::vm::Gc;

static HEAP: OnceLock<Box<MMTK<Gc>>> = OnceLock::new();

pub fn get() -> &'static MMTK<Gc> {
    HEAP.get_or_init(|| {
        let mut builder = MMTKBuilder::new_no_env_vars();
        let options = &mut builder.options;
        let known = options.plan.set(PlanSelector::Immix)
            && options.gc_trigger.set(GCTriggerSelector::Delegated)
            && options.no_finalizer.set(true)
            && options.no_reference_types.set(true)
            // Memory to move objects to, and none moves.
            && options.immix_defrag_headroom_percent.set(0);
        assert!(known, "MMTk refused its options");
        memory_manager::mmtk_init(&builder)
    })
}
