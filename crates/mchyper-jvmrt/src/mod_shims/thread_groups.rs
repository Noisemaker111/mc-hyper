//! Attach the interpreter's execution thread using the JDK 21 bootstrap constructors.
//! The JDK owns the group hierarchy, access checks, priority inheritance and all getters.
use super::*;

const THREAD: &str = "java/lang/Thread";
const GROUP: &str = "java/lang/ThreadGroup";
const CURRENT: &str = "()Ljava/lang/Thread;";
const GROUP_NAME: &str = "(Ljava/lang/ThreadGroup;Ljava/lang/String;)V";

pub(super) fn register(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    count: &mut usize,
) {
    // Only the attached platform thread executes here. Thread$Constants uses its
    // carrier to find the root group even when no virtual thread has been created.
    for method in ["currentCarrierThread", "currentThread"] {
        reg_ctx(loader, state, count, THREAD, method, CURRENT, current);
    }
}

fn current(
    loader: &mut ModClassLoader,
    state: &Arc<Mutex<ShimState>>,
    rt: &mut McRuntime,
    _: &[JValue],
) -> Result<Option<JValue>, ClassLoadError> {
    if let Some(thread) = lock(state).main_thread {
        return Ok(Some(JValue::Ref(thread)));
    }

    let root = loader.new_instance(GROUP, rt)?;
    loader.invoke_constructor(root, GROUP, "()V", &[], rt)?;
    let main = loader.new_instance(GROUP, rt)?;
    let name = JValue::Ref(rt.heap.alloc_string("main"));
    loader.invoke_constructor(main, GROUP, GROUP_NAME, &[JValue::Ref(root), name], rt)?;

    let thread = loader.new_instance(THREAD, rt)?;
    // Thread.<init> recognizes attachment by currentThread() == this.
    // Publish before re-entry and release the state lock across Java calls.
    lock(state).main_thread = Some(thread);
    if let Err(error) = attach(loader, rt, thread, main) {
        lock(state).main_thread = None;
        return Err(error);
    }
    Ok(Some(JValue::Ref(thread)))
}

fn attach(
    loader: &mut ModClassLoader,
    rt: &mut McRuntime,
    thread: ObjHandle,
    main: ObjHandle,
) -> Result<(), ClassLoadError> {
    let name = JValue::Ref(rt.heap.alloc_string("main"));
    loader.invoke_constructor(thread, THREAD, GROUP_NAME, &[JValue::Ref(main), name], rt)?;

    // The VM publishes the running status after construction. Other instances
    // retain the JDK's NEW status until a real start operation is available.
    let slot = loader
        .field_slot(THREAD, "holder", "Ljava/lang/Thread$FieldHolder;")
        .ok_or_else(|| ClassLoadError::FieldNotFound("java/lang/Thread.holder".into()))?;
    let holder = rt
        .heap
        .get_field(thread, slot)
        .map_err(|e| ClassLoadError::NativeBridgeError(format!("reading Thread.holder: {e:?}")))?
        .as_ref()
        .ok_or_else(|| {
            ClassLoadError::NativeBridgeError("Thread constructor did not attach a holder".into())
        })?;
    let status = loader
        .field_slot("java/lang/Thread$FieldHolder", "threadStatus", "I")
        .ok_or_else(|| {
            ClassLoadError::FieldNotFound("java/lang/Thread$FieldHolder.threadStatus".into())
        })?;
    // jvmti.h: JVMTI_THREAD_STATE_ALIVE | JVMTI_THREAD_STATE_RUNNABLE
    rt.heap
        .set_field(holder, status, JValue::I32(1 | 4))
        .map_err(|e| ClassLoadError::NativeBridgeError(format!("setting threadStatus: {e:?}")))
}

#[cfg(test)]
mod tests;
