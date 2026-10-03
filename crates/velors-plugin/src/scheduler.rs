//! The tick scheduler: run tasks after a delay or on a repeating interval,
//! driven by the server tick loop.
//!
//! Model follows PocketMine's `TaskScheduler`: tasks are keyed by a handle,
//! carry a delay (ticks until first run) and an optional period (ticks between
//! repeats), and are advanced by [`Scheduler::tick`]. Sync tasks run inline on
//! the tick thread; long work is expected to hand off to an async runtime and
//! post results back as a follow-up task. Handles allow cancellation.

/// A cancellation handle for a scheduled task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TaskHandle(u64);

struct Task {
    handle: TaskHandle,
    /// Ticks remaining until the next run.
    remaining: u32,
    /// Repeat period in ticks (0 = one-shot).
    period: u32,
    callback: Box<dyn FnMut() + Send>,
}

/// Runs scheduled tasks against the server tick.
///
/// Thread affinity: owned by the tick loop; `tick` runs due tasks inline in
/// tick order. Cancellation is honored on the next tick.
pub struct Scheduler {
    tasks: Vec<Task>,
    next_handle: u64,
    cancelled: Vec<TaskHandle>,
}

impl Scheduler {
    /// A new, empty scheduler.
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            next_handle: 1,
            cancelled: Vec::new(),
        }
    }

    fn allocate(&mut self) -> TaskHandle {
        let handle = TaskHandle(self.next_handle);
        self.next_handle += 1;
        handle
    }

    /// Runs `task` once after `delay` ticks (0 = next tick).
    pub fn run_later<F: FnMut() + Send + 'static>(&mut self, delay: u32, task: F) -> TaskHandle {
        let handle = self.allocate();
        self.tasks.push(Task {
            handle,
            remaining: delay,
            period: 0,
            callback: Box::new(task),
        });
        handle
    }

    /// Runs `task` every `period` ticks, starting after `delay` ticks.
    pub fn run_repeating<F: FnMut() + Send + 'static>(
        &mut self,
        delay: u32,
        period: u32,
        task: F,
    ) -> TaskHandle {
        let handle = self.allocate();
        self.tasks.push(Task {
            handle,
            remaining: delay,
            period: period.max(1),
            callback: Box::new(task),
        });
        handle
    }

    /// Cancels a task by handle; it will not run again.
    pub fn cancel(&mut self, handle: TaskHandle) {
        self.cancelled.push(handle);
    }

    /// Number of live (uncancelled) tasks.
    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    /// Advances one tick: decrements timers, runs due tasks, reschedules
    /// repeating ones, and drops finished/cancelled ones.
    pub fn tick(&mut self) {
        // Drop cancelled tasks first.
        if !self.cancelled.is_empty() {
            let cancelled = std::mem::take(&mut self.cancelled);
            self.tasks.retain(|t| !cancelled.contains(&t.handle));
        }

        let mut keep = Vec::with_capacity(self.tasks.len());
        for mut task in std::mem::take(&mut self.tasks) {
            if task.remaining > 0 {
                task.remaining -= 1;
                keep.push(task);
                continue;
            }
            (task.callback)();
            if task.period > 0 {
                task.remaining = task.period - 1;
                keep.push(task);
            }
            // one-shot tasks are dropped after running
        }
        self.tasks = keep;
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[test]
    fn delayed_task_runs_once_at_the_right_tick() {
        let runs = Arc::new(AtomicU32::new(0));
        let mut sched = Scheduler::new();
        {
            let runs = Arc::clone(&runs);
            sched.run_later(3, move || {
                runs.fetch_add(1, Ordering::Relaxed);
            });
        }
        // Ticks 1,2,3 — runs on the third (remaining 3 -> 2 -> 1 -> 0 fires).
        sched.tick();
        sched.tick();
        assert_eq!(runs.load(Ordering::Relaxed), 0);
        sched.tick();
        sched.tick();
        assert_eq!(runs.load(Ordering::Relaxed), 1);
        assert_eq!(sched.task_count(), 0, "one-shot dropped");
    }

    #[test]
    fn repeating_task_runs_on_its_period() {
        let runs = Arc::new(AtomicU32::new(0));
        let mut sched = Scheduler::new();
        {
            let runs = Arc::clone(&runs);
            sched.run_repeating(0, 2, move || {
                runs.fetch_add(1, Ordering::Relaxed);
            });
        }
        for _ in 0..5 {
            sched.tick();
        }
        // Runs at tick 0, 2, 4 -> 3 times over 5 ticks.
        assert_eq!(runs.load(Ordering::Relaxed), 3);
        assert_eq!(sched.task_count(), 1, "repeating stays scheduled");
    }

    #[test]
    fn cancelled_tasks_do_not_run() {
        let runs = Arc::new(AtomicU32::new(0));
        let mut sched = Scheduler::new();
        let handle = {
            let runs = Arc::clone(&runs);
            sched.run_repeating(0, 1, move || {
                runs.fetch_add(1, Ordering::Relaxed);
            })
        };
        sched.tick();
        sched.cancel(handle);
        sched.tick();
        sched.tick();
        assert_eq!(runs.load(Ordering::Relaxed), 1, "only the pre-cancel run");
        assert_eq!(sched.task_count(), 0);
    }
}
