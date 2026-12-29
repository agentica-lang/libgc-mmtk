//! Stops the program for a collection. MMTk's threads collect, and the thread of the program waits for them.
//!
//! Only the first thread that uses the library can be stopped. When a second one comes nothing is collected any more,
//! also after it ends: it may have left the only pointer to an object where nobody looks, as in its result.

use std::ffi::c_void;
use std::ops::Range;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use mmtk::memory_manager;
use mmtk::util::{Address, VMThread};
use mmtk::{MMTK, Mutator};

use crate::vm::Gc;

unsafe extern "C" {
    safe fn gcm_find_stack();
    safe fn gcm_on_stack() -> bool;
    safe fn gcm_stop();
    fn gcm_start_thread(run: extern "C" fn(*mut c_void) -> *mut c_void, arg: *mut c_void) -> bool;
}

#[derive(PartialEq)]
enum Phase {
    Running,
    /// The thread asked for a collection and goes to `stop`.
    Requested,
    Stopped,
}

struct World {
    phase: Phase,
    threads: usize,
    /// Of the first thread.
    mutator: *mut Mutator<Gc>,
    roots: Vec<Range<Address>>,
    /// The process that has MMTk's threads: a fork does not copy them.
    workers_in: Option<u32>,
}

// SAFETY: the pointer is used only while its thread is stopped, by MMTk's threads.
unsafe impl Send for World {}

static WORLD: Mutex<World> = Mutex::new(World {
    phase: Phase::Running,
    threads: 0,
    mutator: std::ptr::null_mut(),
    roots: Vec::new(),
    workers_in: None,
});
static CHANGED: Condvar = Condvar::new();

fn lock() -> MutexGuard<'static, World> {
    WORLD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wait_while(phase: impl Fn(&Phase) -> bool) -> MutexGuard<'static, World> {
    CHANGED
        .wait_while(lock(), |world| phase(&world.phase))
        .unwrap_or_else(PoisonError::into_inner)
}

/// The calling thread is going to use the heap. It waits for the end of a collection, and none starts after a second
/// thread joins.
pub fn join(bind: impl FnOnce() -> *mut Mutator<Gc>) -> *mut Mutator<Gc> {
    let mut world = wait_while(|phase| *phase != Phase::Running);
    let mutator = bind();
    world.threads += 1;
    if world.threads == 1 {
        world.mutator = mutator;
        gcm_find_stack();
    }
    mutator
}

impl World {
    fn can_collect(&self) -> bool {
        self.threads == 1
            && self.workers_in.is_none_or(|id| id == std::process::id())
            && gcm_on_stack()
    }
}

/// Asked by a thread that joined.
pub fn can_collect() -> bool {
    lock().can_collect()
}

/// True: the calling thread has to ask MMTk for a collection now.
pub fn request(mmtk: &'static MMTK<Gc>) -> bool {
    let mut world = lock();
    if !world.can_collect() {
        return false;
    }
    if world.workers_in.is_none() {
        world.workers_in = Some(std::process::id());
        memory_manager::initialize_collection(mmtk, VMThread::UNINITIALIZED);
    }
    world.phase = Phase::Requested;
    true
}

/// Called by the thread of the program, after `request`. Returns when the collection ended.
pub fn stop() {
    gcm_stop();
}

/// False: no collection was requested.
pub fn stop_if_requested() -> bool {
    let requested = lock().phase == Phase::Requested;
    if requested {
        stop();
    }
    requested
}

pub fn add_root(root: Range<Address>) {
    lock().roots.push(root);
}

pub fn wait_for_collection() {
    let mut world = lock();
    assert!(
        world.phase == Phase::Requested,
        "stopped without a collection"
    );
    world.phase = Phase::Stopped;
    drop(world);
    CHANGED.notify_all();
    drop(wait_while(|phase| *phase == Phase::Stopped));
}

/// Called by MMTk's threads.
pub fn wait_until_stopped() -> *mut Mutator<Gc> {
    wait_while(|phase| *phase != Phase::Stopped).mutator
}

pub fn mutator() -> *mut Mutator<Gc> {
    lock().mutator
}

pub fn take_roots() -> Vec<Range<Address>> {
    std::mem::take(&mut lock().roots)
}

pub fn resume() {
    lock().phase = Phase::Running;
    CHANGED.notify_all();
}

pub fn start_thread(run: impl FnOnce() + Send + 'static) {
    type Run = Box<dyn FnOnce() + Send>;
    extern "C" fn enter(arg: *mut c_void) -> *mut c_void {
        // SAFETY: it is the box below, and only this thread gets it.
        let run = unsafe { Box::from_raw(arg.cast::<Run>()) };
        run();
        std::ptr::null_mut()
    }
    let run: Box<Run> = Box::new(Box::new(run));
    // SAFETY: `enter` takes the box, and what is in it can go to another thread.
    if !unsafe { gcm_start_thread(enter, Box::into_raw(run).cast()) } {
        eprintln!("libgc-mmtk: the system gives no thread to collect with");
        std::process::abort();
    }
}
