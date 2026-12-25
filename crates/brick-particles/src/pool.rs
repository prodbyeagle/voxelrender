//! Which part of the buffer of particles is in use.

use std::collections::VecDeque;

/// Particles that can be stored at once. A power of two.
pub const POOL_ROOM: usize = 1 << 20;

/// Places are given out in a circle, and become free again in the same order. Whoever asks says how
/// long they are needed at most, so nobody has to look for particles that are gone, and nothing has to
/// be read back from the GPU. If there are too many, the oldest ones make room.
#[derive(Debug, Default)]
pub(crate) struct Pool {
    /// The first place in use and the first free one, counted without ever starting over.
    tail: u64,
    head: u64,
    /// Up to which place particles are gone after some time.
    batches: VecDeque<(u64, f64)>,
}

impl Pool {
    /// Takes `count` places until a point in time. Returns the first one, and how many there are.
    pub fn take(&mut self, count: usize, until: f64) -> (u32, u32) {
        let count = count.min(POOL_ROOM) as u64;
        let first = self.head;
        self.head += count;
        self.tail = self.tail.max(self.head.saturating_sub(POOL_ROOM as u64));
        match self.batches.back_mut() {
            // A frame may ask for many. As the places become free in order, only the longest counts.
            Some(last) if last.1 >= until => last.0 = self.head,
            _ => self.batches.push_back((self.head, until)),
        }
        (Self::place(first), count as u32)
    }

    /// Frees what is gone by now.
    pub fn free(&mut self, now: f64) {
        while let Some((end, _)) = self.batches.front().filter(|(_, until)| *until <= now) {
            self.tail = self.tail.max(*end);
            self.batches.pop_front();
        }
    }

    /// The first place in use, and how many there are from there on, in a circle.
    pub fn used(&self) -> (u32, u32) {
        (Self::place(self.tail), (self.head - self.tail) as u32)
    }

    fn place(count: u64) -> u32 {
        (count % POOL_ROOM as u64) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_become_free_in_order() {
        let mut pool = Pool::default();
        assert_eq!(pool.used(), (0, 0));
        assert_eq!(pool.take(10, 5.0), (0, 10));
        // Gone earlier, but there is still something before it.
        assert_eq!(pool.take(20, 2.0), (10, 20));
        assert_eq!(pool.take(5, 9.0), (30, 5));
        pool.free(3.0);
        assert_eq!(pool.used(), (0, 35));
        pool.free(5.0);
        assert_eq!(pool.used(), (30, 5));
        pool.free(9.0);
        assert_eq!(pool.used(), (35, 0));
    }

    #[test]
    fn the_oldest_make_room() {
        let mut pool = Pool::default();
        pool.take(POOL_ROOM - 10, 5.0);
        assert_eq!(pool.take(30, 6.0), (POOL_ROOM as u32 - 10, 30));
        assert_eq!(pool.used(), (20, POOL_ROOM as u32));
        // More than there is room for.
        assert_eq!(pool.take(3 * POOL_ROOM, 7.0).1, POOL_ROOM as u32);
        assert_eq!(pool.used(), (20, POOL_ROOM as u32));
        pool.free(6.5);
        assert_eq!(pool.used().1, POOL_ROOM as u32);
        pool.free(7.0);
        assert_eq!(pool.used(), (20, 0));
    }
}
