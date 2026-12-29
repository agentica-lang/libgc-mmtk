use std::sync::OnceLock;

use mmtk::util::options::{GCTriggerSelector, PlanSelector};
use mmtk::{MMTK, MMTKBuilder, memory_manager};

use crate::vm::Gc;

static HEAP: OnceLock<Box<MMTK<Gc>>> = OnceLock::new();

pub fn get() -> &'static MMTK<Gc> {
    HEAP.get_or_init(|| {
        let mut builder = MMTKBuilder::new_no_env_vars();
        let known = builder.options.plan.set(PlanSelector::Immix)
            && builder.options.gc_trigger.set(GCTriggerSelector::Delegated);
        assert!(known, "MMTk refused its options");
        memory_manager::mmtk_init(&builder)
    })
}
