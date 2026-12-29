use std::sync::OnceLock;

use mmtk::util::options::{GCTriggerSelector, PlanSelector};
use mmtk::{MMTK, MMTKBuilder, memory_manager};

use crate::vm::Gc;

pub struct Heap {
    pub mmtk: Box<MMTK<Gc>>,
    /// A larger object goes to MMTk's space of large objects.
    pub max_small_bytes: usize,
}

static HEAP: OnceLock<Heap> = OnceLock::new();

pub fn get() -> &'static Heap {
    HEAP.get_or_init(|| {
        let mut builder = MMTKBuilder::new_no_env_vars();
        let options = &mut builder.options;
        let known = options.plan.set(PlanSelector::Immix)
            && options.gc_trigger.set(GCTriggerSelector::Delegated)
            // Memory to move objects to, and none moves.
            && options.immix_defrag_headroom_percent.set(0);
        assert!(known, "MMTk refused its options");
        let mmtk = memory_manager::mmtk_init(&builder);
        let max_small_bytes = mmtk
            .get_plan()
            .constraints()
            .max_non_los_default_alloc_bytes;
        Heap {
            mmtk,
            max_small_bytes,
        }
    })
}
