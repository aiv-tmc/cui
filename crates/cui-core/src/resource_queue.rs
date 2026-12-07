//! Bounded, backend-neutral scheduling for asynchronous resource work.
//!
//! The queue only orders load tickets. It deliberately does not create threads,
//! perform I/O, decode assets, or own decoded/GPU memory; the host application
//! decides how to execute each returned task.

use std::collections::VecDeque;

use crate::resource::{ResourceLoadToken, ResourceType};

/// Scheduling class. Higher-priority work is always popped first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ResourcePriority {
    Critical = 3,
    High = 2,
    #[default]
    Normal = 1,
    Low = 0,
}

/// A queued load request. `id` is unique within one queue instance.
pub struct ResourceTask<T: ResourceType> {
    pub id: u64,
    pub token: ResourceLoadToken<T>,
    pub priority: ResourcePriority,
}

/// Result of attempting to enqueue a load ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueError {
    Full,
    IdentifierExhausted,
}

impl<T: ResourceType> Copy for ResourceTask<T> {}
impl<T: ResourceType> Clone for ResourceTask<T> { fn clone(&self) -> Self { *self } }
impl<T: ResourceType> std::fmt::Debug for ResourceTask<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResourceTask").field("id", &self.id).field("token", &self.token)
            .field("priority", &self.priority).finish()
    }
}

/// Small bounded priority queue with FIFO ordering inside each priority.
///
/// Cancellation removes a task before it is handed to the host. Once `pop`
/// returns a task, cancellation is the host's responsibility; its token can
/// still be checked against `ResourceRegistry` before expensive work or commit.
#[derive(Clone, Debug)]
pub struct ResourceTaskQueue<T: ResourceType> {
    buckets: [VecDeque<ResourceTask<T>>; 4],
    capacity: usize,
    next_id: u64,
    len: usize,
}

impl<T: ResourceType> Default for ResourceTaskQueue<T> {
    fn default() -> Self { Self::new(256) }
}

impl<T: ResourceType> ResourceTaskQueue<T> {
    pub fn new(capacity: usize) -> Self {
        Self { buckets: std::array::from_fn(|_| VecDeque::new()), capacity,
            next_id: 1, len: 0 }
    }

    /// Enqueues a ticket, preserving insertion order among equal priorities.
    pub fn enqueue(&mut self, token: ResourceLoadToken<T>, priority: ResourcePriority) -> Result<u64, QueueError> {
        if self.len >= self.capacity { return Err(QueueError::Full); }
        let id = self.next_id;
        if id == 0 { return Err(QueueError::IdentifierExhausted); }
        self.next_id = self.next_id.checked_add(1).unwrap_or(0);
        self.buckets[priority as usize].push_back(ResourceTask { id, token, priority });
        self.len += 1;
        Ok(id)
    }

    /// Removes and returns the next task, preferring Critical over Low.
    pub fn pop(&mut self) -> Option<ResourceTask<T>> {
        for index in (0..self.buckets.len()).rev() {
            if let Some(task) = self.buckets[index].pop_front() {
                self.len -= 1;
                return Some(task);
            }
        }
        None
    }

    /// Removes up to `limit` tasks in priority/FIFO order.
    ///
    /// Hosts can use this to submit a bounded batch to a worker pool without
    /// repeatedly locking or polling the queue for each individual task.
    pub fn pop_batch(&mut self, limit: usize) -> Vec<ResourceTask<T>> {
        let count = limit.min(self.len);
        let mut tasks = Vec::with_capacity(count);
        for _ in 0..count {
            if let Some(task) = self.pop() { tasks.push(task); } else { break; }
        }
        tasks
    }

    /// Returns the next task without removing it.
    pub fn peek(&self) -> Option<ResourceTask<T>> {
        for index in (0..self.buckets.len()).rev() {
            if let Some(task) = self.buckets[index].front() { return Some(*task); }
        }
        None
    }

    /// Checks whether a task is still waiting in the queue.
    pub fn contains(&self, id: u64) -> bool {
        self.buckets.iter().any(|bucket| bucket.iter().any(|task| task.id == id))
    }

    /// Changes a queued task's priority. The task is appended to the end of
    /// its new priority bucket, preserving FIFO order for existing peers.
    /// Returns false when the task is not queued or its priority is unchanged.
    pub fn reprioritize(&mut self, id: u64, priority: ResourcePriority) -> bool {
        let source = self.buckets.iter().position(|bucket| bucket.iter().any(|task| task.id == id));
        let Some(source) = source else { return false; };
        let index = self.buckets[source].iter().position(|task| task.id == id).unwrap();
        if self.buckets[source][index].priority == priority { return false; }
        let Some(mut task) = self.buckets[source].remove(index) else { return false; };
        task.priority = priority;
        self.buckets[priority as usize].push_back(task);
        true
    }

    /// Cancels a task that has not yet been handed to the host executor.
    pub fn cancel(&mut self, id: u64) -> bool {
        for bucket in &mut self.buckets {
            if let Some(index) = bucket.iter().position(|task| task.id == id) {
                bucket.remove(index);
                self.len -= 1;
                return true;
            }
        }
        false
    }

    /// Removes all queued work and returns the number of discarded tasks.
    pub fn clear(&mut self) -> usize {
        let removed = self.len;
        for bucket in &mut self.buckets { bucket.clear(); }
        self.len = 0;
        removed
    }

    pub fn len(&self) -> usize { self.len }
    pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn capacity(&self) -> usize { self.capacity }
    pub fn remaining_capacity(&self) -> usize { self.capacity.saturating_sub(self.len) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resource::{Image, ResourceDescriptor, ResourceRegistry};

    fn token(registry: &mut ResourceRegistry, name: &str) -> ResourceLoadToken<Image> {
        let request = registry.request::<Image>(ResourceDescriptor::new(name).unwrap());
        registry.load_token(request.handle).unwrap()
    }

    #[test]
    fn priority_order_and_fifo_are_stable() {
        let mut registry = ResourceRegistry::new();
        let mut queue = ResourceTaskQueue::new(8);
        let low = token(&mut registry, "asset://low");
        let normal_a = token(&mut registry, "asset://normal-a");
        let normal_b = token(&mut registry, "asset://normal-b");
        let critical = token(&mut registry, "asset://critical");
        queue.enqueue(low, ResourcePriority::Low).unwrap();
        let first_normal = queue.enqueue(normal_a, ResourcePriority::Normal).unwrap();
        queue.enqueue(normal_b, ResourcePriority::Normal).unwrap();
        queue.enqueue(critical, ResourcePriority::Critical).unwrap();
        assert_eq!(queue.pop().unwrap().priority, ResourcePriority::Critical);
        assert_eq!(queue.pop().unwrap().id, first_normal);
        assert_eq!(queue.pop().unwrap().priority, ResourcePriority::Normal);
        assert_eq!(queue.pop().unwrap().priority, ResourcePriority::Low);
        assert!(queue.is_empty());
    }

    #[test]
    fn bounded_queue_rejects_overflow_and_recovers_after_pop() {
        let mut registry = ResourceRegistry::new();
        let mut queue = ResourceTaskQueue::new(1);
        queue.enqueue(token(&mut registry, "asset://one"), ResourcePriority::Normal).unwrap();
        assert_eq!(queue.enqueue(token(&mut registry, "asset://two"), ResourcePriority::Normal), Err(QueueError::Full));
        queue.pop();
        assert!(queue.enqueue(token(&mut registry, "asset://three"), ResourcePriority::Normal).is_ok());
    }

    #[test]
    fn pop_batch_respects_priority_fifo_and_limit() {
        let mut registry = ResourceRegistry::new();
        let mut queue = ResourceTaskQueue::new(8);
        let low = queue.enqueue(token(&mut registry, "asset://batch-low"), ResourcePriority::Low).unwrap();
        let normal_a = queue.enqueue(token(&mut registry, "asset://batch-normal-a"), ResourcePriority::Normal).unwrap();
        let normal_b = queue.enqueue(token(&mut registry, "asset://batch-normal-b"), ResourcePriority::Normal).unwrap();
        let high = queue.enqueue(token(&mut registry, "asset://batch-high"), ResourcePriority::High).unwrap();

        let batch = queue.pop_batch(2);
        assert_eq!(batch.iter().map(|task| task.id).collect::<Vec<_>>(), vec![high, normal_a]);
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.pop_batch(0).len(), 0);
        assert_eq!(queue.pop_batch(8).iter().map(|task| task.id).collect::<Vec<_>>(), vec![normal_b, low]);
        assert!(queue.is_empty());
    }

    #[test]
    fn reprioritization_moves_work_without_changing_queue_length() {
        let mut registry = ResourceRegistry::new();
        let mut queue = ResourceTaskQueue::new(4);
        let low = queue.enqueue(token(&mut registry, "asset://low"), ResourcePriority::Low).unwrap();
        let high = queue.enqueue(token(&mut registry, "asset://high"), ResourcePriority::High).unwrap();
        assert_eq!(queue.peek().unwrap().id, high);
        assert!(queue.contains(low));
        assert!(queue.reprioritize(low, ResourcePriority::Critical));
        assert_eq!(queue.len(), 2);
        assert_eq!(queue.peek().unwrap().id, low);
        assert!(!queue.reprioritize(low, ResourcePriority::Critical));
        assert!(queue.reprioritize(low, ResourcePriority::Normal));
        assert_eq!(queue.pop().unwrap().id, high);
        assert_eq!(queue.pop().unwrap().id, low);
        assert!(!queue.contains(low));
    }

    #[test]
    fn cancellation_and_clear_update_queue_length() {
        let mut registry = ResourceRegistry::new();
        let mut queue = ResourceTaskQueue::new(4);
        let first = queue.enqueue(token(&mut registry, "asset://one"), ResourcePriority::Low).unwrap();
        queue.enqueue(token(&mut registry, "asset://two"), ResourcePriority::High).unwrap();
        assert!(queue.cancel(first));
        assert!(!queue.cancel(first));
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.clear(), 1);
        assert!(queue.is_empty());
    }
}
