//! 通道调度：保证输入/视频不被可靠流阻塞。
//!
//! 技术文档 §5.3 的关键约束：
//! > 输入和视频绝不共用一条可靠有序流。否则一个视频包重传会卡住鼠标，
//! > 这是远控体验的致命伤。
//!
//! 本模块把该约束固化成可测试的调度器：所有通道共用一个发送调度器，
//! **按优先级出队**，因此 `file` 通道堆积再多也不会延迟 `input`。

use std::collections::VecDeque;

use lited_protocol::message::Channel;

/// 排队中的消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedMessage {
    pub channel: Channel,
    pub seq: u64,
    pub payload: Vec<u8>,
    pub enqueued_ms: u64,
}

/// 入队结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnqueueOutcome {
    Enqueued,
    /// 不可靠通道队列已满，丢弃队首（过期）消息
    DroppedOldest,
}

/// 按优先级调度的发送队列。
#[derive(Debug)]
pub struct SendScheduler {
    queues: Vec<VecDeque<QueuedMessage>>,
    unreliable_capacity: usize,
    dropped: [u64; 6],
}

const CHANNEL_COUNT: usize = 6;

fn slot(channel: Channel) -> usize {
    match channel {
        Channel::Control => 0,
        Channel::Input => 1,
        Channel::Video => 2,
        Channel::Audio => 3,
        Channel::Clipboard => 4,
        Channel::File => 5,
    }
}

impl SendScheduler {
    /// `unreliable_capacity`：单个不可靠通道最多缓存多少条消息。
    pub fn new(unreliable_capacity: usize) -> Self {
        let mut queues = Vec::with_capacity(CHANNEL_COUNT);
        for _ in 0..CHANNEL_COUNT {
            queues.push(VecDeque::new());
        }
        Self { queues, unreliable_capacity: unreliable_capacity.max(1), dropped: [0; CHANNEL_COUNT] }
    }

    pub fn enqueue(
        &mut self,
        channel: Channel,
        seq: u64,
        payload: Vec<u8>,
        now_ms: u64,
    ) -> EnqueueOutcome {
        let idx = slot(channel);
        let queue = &mut self.queues[idx];
        let mut outcome = EnqueueOutcome::Enqueued;

        if !channel.reliable() && queue.len() >= self.unreliable_capacity {
            // 不可靠通道：过期消息直接放弃，不重传
            queue.pop_front();
            self.dropped[idx] += 1;
            outcome = EnqueueOutcome::DroppedOldest;
        }

        queue.push_back(QueuedMessage { channel, seq, payload, enqueued_ms: now_ms });
        outcome
    }

    /// 取出发送优先级最高的一条消息。
    pub fn next(&mut self) -> Option<QueuedMessage> {
        for queue in self.queues.iter_mut() {
            if let Some(msg) = queue.pop_front() {
                return Some(msg);
            }
        }
        None
    }

    /// 一次最多取 `max` 条，顺序仍是优先级顺序。
    pub fn drain(&mut self, max: usize) -> Vec<QueuedMessage> {
        let mut out = Vec::with_capacity(max);
        while out.len() < max {
            match self.next() {
                Some(m) => out.push(m),
                None => break,
            }
        }
        out
    }

    pub fn backlog(&self, channel: Channel) -> usize {
        self.queues[slot(channel)].len()
    }

    pub fn dropped(&self, channel: Channel) -> u64 {
        self.dropped[slot(channel)]
    }

    pub fn total_backlog(&self) -> usize {
        self.queues.iter().map(|q| q.len()).sum()
    }
}

impl Default for SendScheduler {
    fn default() -> Self {
        Self::new(8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_never_blocked_by_file_backlog() {
        let mut sched = SendScheduler::new(8);
        // 先堆 500 条可靠文件消息
        for i in 0..500u64 {
            assert_eq!(
                sched.enqueue(Channel::File, i, vec![0u8; 64], i),
                EnqueueOutcome::Enqueued
            );
        }
        // 再入队一条鼠标事件
        sched.enqueue(Channel::Input, 1, vec![1, 2, 3], 600);
        assert_eq!(sched.backlog(Channel::File), 500);

        // 第一条出队的必须是输入事件，而不是文件
        let first = sched.next().unwrap();
        assert_eq!(first.channel, Channel::Input);
        // 之后才是文件
        assert_eq!(sched.next().unwrap().channel, Channel::File);
    }

    #[test]
    fn control_precedes_everything() {
        let mut sched = SendScheduler::new(8);
        sched.enqueue(Channel::Video, 1, vec![0; 10], 0);
        sched.enqueue(Channel::Input, 1, vec![0; 10], 0);
        sched.enqueue(Channel::Control, 1, vec![0; 10], 0);
        assert_eq!(sched.next().unwrap().channel, Channel::Control);
        assert_eq!(sched.next().unwrap().channel, Channel::Input);
        assert_eq!(sched.next().unwrap().channel, Channel::Video);
    }

    #[test]
    fn unreliable_channel_drops_oldest_when_full() {
        let mut sched = SendScheduler::new(3);
        for i in 0..5u64 {
            sched.enqueue(Channel::Video, i, vec![0u8; 4], i);
        }
        assert_eq!(sched.backlog(Channel::Video), 3);
        assert_eq!(sched.dropped(Channel::Video), 2);
        // 保留的是最新的 3 帧：seq 2、3、4
        let seqs: Vec<u64> = sched.drain(10).iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![2, 3, 4]);
    }

    #[test]
    fn reliable_channel_never_drops() {
        let mut sched = SendScheduler::new(2);
        for i in 0..10u64 {
            sched.enqueue(Channel::Clipboard, i, vec![0u8; 4], i);
        }
        assert_eq!(sched.backlog(Channel::Clipboard), 10);
        assert_eq!(sched.dropped(Channel::Clipboard), 0);
    }

    #[test]
    fn fifo_within_same_channel() {
        let mut sched = SendScheduler::new(8);
        for i in 0..3u64 {
            sched.enqueue(Channel::Input, i, vec![i as u8], i);
        }
        let seqs: Vec<u64> = sched.drain(3).iter().map(|m| m.seq).collect();
        assert_eq!(seqs, vec![0, 1, 2]);
    }

    #[test]
    fn drain_is_bounded() {
        let mut sched = SendScheduler::new(8);
        for i in 0..50u64 {
            sched.enqueue(Channel::File, i, vec![0u8; 1], i);
        }
        assert_eq!(sched.drain(10).len(), 10);
        assert_eq!(sched.backlog(Channel::File), 40);
    }
}
