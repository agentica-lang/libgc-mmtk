//! Stops the program for a collection. MMTk's threads collect, and the thread of the program waits for them.
//!
//! Only the first thread that uses the library can be stopped. When a second one comes nothing is collected any more,
//! also after it ends: it may have left the only pointer to an object where nobody looks, as in its result.

use std::ffi::{c_int, c_void};
use std::io::{Write, stderr};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use mmtk::memory_manager;
use mmtk::util::{Address, VMThread};
use mmtk::{MMTK, Mutator};

use crate::mark;
use crate::vm::Gc;

unsafe extern "C" {
    pub safe fn gcm_is_main_thread() -> bool;
    safe fn gcm_find_stack() -> bool;
    safe fn gcm_on_stack() -> bool;
    safe fn gcm_stop();
    fn gcm_start_thread(run: extern "C" fn(*mut c_void) -> *mut c_void, arg: *mut c_void) -> bool;
    safe fn pthread_atfork(
        before: Option<extern "C" fn()>,
        in_parent: Option<extern "C" fn()>,
        in_child: Option<extern "C" fn()>,
    ) -> c_int;
}

/// Why nothing can be collected. Each one is said once.
#[derive(Clone, Copy)]
enum Obstacle {
    UnknownStack,
    SecondThread,
    Forked,
    OtherStack,
    NoWorkers,
    NothingYet,
}

impl Obstacle {
    fn warn(self) {
        static SAID: AtomicU8 = AtomicU8::new(0);
        let bit = 1 << self as u8;
        if SAID.fetch_or(bit, Ordering::Relaxed) & bit != 0 {
            return;
        }
        let why = match self {
            // There is nothing to collect.
            Obstacle::NothingYet => return,
            Obstacle::UnknownStack => "the system does not tell where the stack is",
            Obstacle::SecondThread => "more than one thread has used the library",
            Obstacle::Forked => "this is the child of a fork, and the parent had collected",
            Obstacle::OtherStack => "the program runs on a stack that it made",
            Obstacle::NoWorkers => "the system gives no thread to collect with",
        };
        // Not eprintln, which ends the program when it cannot write.
        let _ = writeln!(
            stderr(),
            "libgc-mmtk: cannot collect, so the heap only grows: {why}"
        );
    }
}

/// In the child of a fork, that has no copy of MMTk's threads.
static FORKED: AtomicBool = AtomicBool::new(false);
static NO_WORKERS: AtomicBool = AtomicBool::new(false);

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
    stack_known: bool,
    /// The process that has MMTk's threads.
    workers_in: Option<u32>,
}

// SAFETY: the pointer is used only while its thread is stopped, by MMTk's threads.
unsafe impl Send for World {}

static WORLD: Mutex<World> = Mutex::new(World {
    phase: Phase::Running,
    threads: 0,
    mutator: std::ptr::null_mut(),
    roots: Vec::new(),
    stack_known: false,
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
        // It fails only without memory. Then `workers_in` still tells almost every child.
        let _ = pthread_atfork(None, None, Some(in_child));
        world.stack_known = gcm_find_stack();
        if !world.stack_known {
            Obstacle::UnknownStack.warn();
        }
    }
    mutator
}

impl World {
    fn obstacle(&self) -> Option<Obstacle> {
        // The pid is for a child of _Fork or of the system call, where no handler runs, and the handler for a child with
        // the same pid in another namespace.
        let elsewhere = self.workers_in.is_some_and(|id| id != std::process::id());
        if elsewhere || FORKED.load(Ordering::Relaxed) {
            Some(Obstacle::Forked)
        } else if NO_WORKERS.load(Ordering::Relaxed) {
            Some(Obstacle::NoWorkers)
        } else if self.threads != 1 {
            Some(Obstacle::SecondThread)
        } else if mark::roots().is_none() {
            Some(Obstacle::NothingYet)
        } else if !self.stack_known {
            Some(Obstacle::UnknownStack)
        } else if !gcm_on_stack() {
            Some(Obstacle::OtherStack)
        } else {
            None
        }
    }
}

/// Asked by a thread that joined.
pub fn can_collect() -> bool {
    lock().obstacle().is_none()
}

/// True: the calling thread has to ask MMTk for a collection now.
pub fn request(mmtk: &'static MMTK<Gc>) -> bool {
    let mut world = lock();
    if world.workers_in.is_none() && world.obstacle().is_none() {
        world.workers_in = Some(std::process::id());
        memory_manager::initialize_collection(mmtk, VMThread::UNINITIALIZED);
    }
    if let Some(obstacle) = world.obstacle() {
        obstacle.warn();
        return false;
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
        // Those that did start wait for ever.
        NO_WORKERS.store(true, Ordering::Relaxed);
    }
}

/// A child has no copy of MMTk's threads. If the parent had none yet, the child can start its own.
extern "C" fn in_child() {
    // The lock is taken only if another thread was in the library, and then `gc.h` says not to use it here.
    let forked = WORLD.try_lock().map_or(true, |mut world| {
        world.phase = Phase::Running;
        world.workers_in.is_some()
    });
    if forked {
        FORKED.store(true, Ordering::Relaxed);
    }
}
