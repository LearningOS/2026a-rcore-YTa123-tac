use crate::sync::{Condvar, Mutex, MutexBlocking, MutexSpin, Semaphore};
use crate::task::{
    block_current_and_run_next, current_process, current_task, ProcessControlBlock,
};
use crate::timer::{add_timer, get_time_ms};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// Return value used when a requested operation would cause a deadlock.
const DEADLOCK: isize = -0xDEAD;

/// Banker's algorithm safety check.
fn is_safe_state(
    mut work: Vec<usize>,
    allocation: &[Vec<usize>],
    need: &[Vec<usize>],
) -> bool {
    let n = allocation.len();
    let m = work.len();
    let mut finish = vec![false; n];
    loop {
        let mut progressed = false;
        for i in 0..n {
            if !finish[i] && (0..m).all(|j| need[i][j] <= work[j]) {
                finish[i] = true;
                for j in 0..m {
                    work[j] += allocation[i][j];
                }
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }
    finish.iter().all(|&done| done)
}

/// Check whether the current pending mutex requests keep the process safe.
fn check_mutex_deadlock(process: &Arc<ProcessControlBlock>) -> bool {
    let (tasks, capacities) = {
        let inner = process.inner_exclusive_access();
        let tasks: Vec<_> = inner.tasks.iter().filter_map(|task| task.clone()).collect();
        let capacities: Vec<usize> = inner
            .mutex_list
            .iter()
            .map(|mutex| if mutex.is_some() { 1 } else { 0 })
            .collect();
        (tasks, capacities)
    };
    let n = tasks.len();
    let m = capacities.len();
    let mut allocation = vec![vec![0usize; m]; n];
    let mut need = vec![vec![0usize; m]; n];
    for (i, task) in tasks.iter().enumerate() {
        let inner = task.inner_exclusive_access();
        for &id in inner.mutex_held.iter() {
            if id < m {
                allocation[i][id] += 1;
            }
        }
        if let Some(id) = inner.mutex_waiting {
            if id < m {
                need[i][id] = 1;
            }
        }
    }
    let mut available = capacities;
    for i in 0..n {
        for j in 0..m {
            available[j] = available[j].saturating_sub(allocation[i][j]);
        }
    }
    is_safe_state(available, &allocation, &need)
}

/// Check whether the current pending semaphore requests keep the process safe.
fn check_semaphore_deadlock(process: &Arc<ProcessControlBlock>) -> bool {
    let (tasks, capacities) = {
        let inner = process.inner_exclusive_access();
        let tasks: Vec<_> = inner.tasks.iter().filter_map(|task| task.clone()).collect();
        let capacities: Vec<usize> = inner
            .semaphore_list
            .iter()
            .map(|sem| sem.as_ref().map(|sem| sem.total()).unwrap_or(0))
            .collect();
        (tasks, capacities)
    };
    let n = tasks.len();
    let m = capacities.len();
    let mut allocation = vec![vec![0usize; m]; n];
    let mut need = vec![vec![0usize; m]; n];
    for (i, task) in tasks.iter().enumerate() {
        let inner = task.inner_exclusive_access();
        for &id in inner.sem_held.iter() {
            if id < m {
                allocation[i][id] += 1;
            }
        }
        if let Some(id) = inner.sem_waiting {
            if id < m {
                need[i][id] = 1;
            }
        }
    }
    let mut available = capacities;
    for i in 0..n {
        for j in 0..m {
            available[j] = available[j].saturating_sub(allocation[i][j]);
        }
    }
    is_safe_state(available, &allocation, &need)
}
/// sleep syscall
pub fn sys_sleep(ms: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_sleep",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let expire_ms = get_time_ms() + ms;
    let task = current_task().unwrap();
    add_timer(expire_ms, task);
    block_current_and_run_next();
    0
}
/// mutex create syscall
pub fn sys_mutex_create(blocking: bool) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mutex: Option<Arc<dyn Mutex>> = if !blocking {
        Some(Arc::new(MutexSpin::new()))
    } else {
        Some(Arc::new(MutexBlocking::new()))
    };
    let mut process_inner = process.inner_exclusive_access();
    if let Some(id) = process_inner
        .mutex_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.mutex_list[id] = mutex;
        id as isize
    } else {
        process_inner.mutex_list.push(mutex);
        process_inner.mutex_list.len() as isize - 1
    }
}
/// mutex lock syscall
pub fn sys_mutex_lock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_lock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let (mutex, detect) = {
        let process_inner = process.inner_exclusive_access();
        (
            Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap()),
            process_inner.deadlock_detect,
        )
    };
    let task = current_task().unwrap();
    if detect && mutex.is_locked() {
        task.inner_exclusive_access().mutex_waiting = Some(mutex_id);
        if !check_mutex_deadlock(&process) {
            task.inner_exclusive_access().mutex_waiting = None;
            return DEADLOCK;
        }
    }
    mutex.lock();
    let mut task_inner = task.inner_exclusive_access();
    task_inner.mutex_waiting = None;
    task_inner.mutex_held.push(mutex_id);
    0
}
/// mutex unlock syscall
pub fn sys_mutex_unlock(mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_mutex_unlock",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mutex = {
        let process_inner = process.inner_exclusive_access();
        Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap())
    };
    mutex.unlock();
    let task = current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    if let Some(pos) = task_inner
        .mutex_held
        .iter()
        .position(|&id| id == mutex_id)
    {
        task_inner.mutex_held.remove(pos);
    }
    0
}
/// semaphore create syscall
pub fn sys_semaphore_create(res_count: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .semaphore_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.semaphore_list[id] = Some(Arc::new(Semaphore::new(res_count)));
        id
    } else {
        process_inner
            .semaphore_list
            .push(Some(Arc::new(Semaphore::new(res_count))));
        process_inner.semaphore_list.len() - 1
    };
    id as isize
}
/// semaphore up syscall
pub fn sys_semaphore_up(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_up",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let sem = {
        let process_inner = process.inner_exclusive_access();
        Arc::clone(process_inner.semaphore_list[sem_id].as_ref().unwrap())
    };
    sem.up();
    let task = current_task().unwrap();
    let mut task_inner = task.inner_exclusive_access();
    if let Some(pos) = task_inner.sem_held.iter().position(|&id| id == sem_id) {
        task_inner.sem_held.remove(pos);
    }
    0
}
/// semaphore down syscall
pub fn sys_semaphore_down(sem_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_semaphore_down",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let (sem, detect) = {
        let process_inner = process.inner_exclusive_access();
        (
            Arc::clone(process_inner.semaphore_list[sem_id].as_ref().unwrap()),
            process_inner.deadlock_detect,
        )
    };
    let task = current_task().unwrap();
    if sem.count() <= 0 {
        task.inner_exclusive_access().sem_waiting = Some(sem_id);
        if detect && !check_semaphore_deadlock(&process) {
            task.inner_exclusive_access().sem_waiting = None;
            return DEADLOCK;
        }
    }
    sem.down();
    let mut task_inner = task.inner_exclusive_access();
    task_inner.sem_waiting = None;
    task_inner.sem_held.push(sem_id);
    0
}
/// condvar create syscall
pub fn sys_condvar_create() -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_create",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let mut process_inner = process.inner_exclusive_access();
    let id = if let Some(id) = process_inner
        .condvar_list
        .iter()
        .enumerate()
        .find(|(_, item)| item.is_none())
        .map(|(id, _)| id)
    {
        process_inner.condvar_list[id] = Some(Arc::new(Condvar::new()));
        id
    } else {
        process_inner
            .condvar_list
            .push(Some(Arc::new(Condvar::new())));
        process_inner.condvar_list.len() - 1
    };
    id as isize
}
/// condvar signal syscall
pub fn sys_condvar_signal(condvar_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_signal",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    drop(process_inner);
    condvar.signal();
    0
}
/// condvar wait syscall
pub fn sys_condvar_wait(condvar_id: usize, mutex_id: usize) -> isize {
    trace!(
        "kernel:pid[{}] tid[{}] sys_condvar_wait",
        current_task().unwrap().process.upgrade().unwrap().getpid(),
        current_task()
            .unwrap()
            .inner_exclusive_access()
            .res
            .as_ref()
            .unwrap()
            .tid
    );
    let process = current_process();
    let process_inner = process.inner_exclusive_access();
    let condvar = Arc::clone(process_inner.condvar_list[condvar_id].as_ref().unwrap());
    let mutex = Arc::clone(process_inner.mutex_list[mutex_id].as_ref().unwrap());
    drop(process_inner);
    condvar.wait(mutex);
    0
}
/// enable deadlock detection syscall
pub fn sys_enable_deadlock_detect(enabled: usize) -> isize {
    trace!("kernel: sys_enable_deadlock_detect");
    if enabled > 1 {
        return -1;
    }
    let process = current_process();
    process.inner_exclusive_access().deadlock_detect = enabled == 1;
    0
}
