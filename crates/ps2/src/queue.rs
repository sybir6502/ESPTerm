//! Kolejka bajtów bez blokad: jeden producent (przerwanie), jeden konsument.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

/// Kolejka o pojemności `N - 1` bajtów.
///
/// Wolno mieć tylko jednego producenta (`push`) i jednego konsumenta (`pop`).
/// Gdy kolejka jest pełna, nowe bajty są odrzucane.
pub struct ByteQueue<const N: usize> {
    buf: UnsafeCell<[u8; N]>,
    head: AtomicUsize,
    tail: AtomicUsize,
}

// SAFETY: producent pisze tylko do komórki `head`, konsument czyta tylko
// komórkę `tail`; kolejność gwarantują Release/Acquire na indeksach.
unsafe impl<const N: usize> Sync for ByteQueue<N> {}

impl<const N: usize> ByteQueue<N> {
    pub const fn new() -> Self {
        ByteQueue {
            buf: UnsafeCell::new([0; N]),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
        }
    }

    /// Dokłada bajt. Zwraca `false`, gdy kolejka jest pełna.
    pub fn push(&self, b: u8) -> bool {
        let head = self.head.load(Ordering::Relaxed);
        let next = (head + 1) % N;
        if next == self.tail.load(Ordering::Acquire) {
            return false;
        }
        // SAFETY: tylko producent pisze pod `head`, a konsument nie czyta
        // tej komórki, dopóki `head` nie zostanie przesunięte.
        unsafe { (*self.buf.get())[head] = b };
        self.head.store(next, Ordering::Release);
        true
    }

    /// Wyjmuje najstarszy bajt.
    pub fn pop(&self) -> Option<u8> {
        let tail = self.tail.load(Ordering::Relaxed);
        if tail == self.head.load(Ordering::Acquire) {
            return None;
        }
        // SAFETY: komórka `tail` została zapisana przed przesunięciem `head`.
        let b = unsafe { (*self.buf.get())[tail] };
        self.tail.store((tail + 1) % N, Ordering::Release);
        Some(b)
    }
}

impl<const N: usize> Default for ByteQueue<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_and_overflow() {
        let q = ByteQueue::<4>::new();
        assert!(q.push(1) && q.push(2) && q.push(3));
        assert!(!q.push(4), "pojemność N-1");
        assert_eq!(q.pop(), Some(1));
        assert!(q.push(4));
        assert_eq!(
            (q.pop(), q.pop(), q.pop(), q.pop()),
            (Some(2), Some(3), Some(4), None)
        );
    }

    #[test]
    fn concurrent_producer_consumer() {
        static Q: ByteQueue<16> = ByteQueue::new();
        let producer = std::thread::spawn(|| {
            for i in 0..10_000u32 {
                while !Q.push(i as u8) {
                    std::thread::yield_now();
                }
            }
        });
        let mut expected = 0u32;
        while expected < 10_000 {
            if let Some(b) = Q.pop() {
                assert_eq!(b, expected as u8);
                expected += 1;
            }
        }
        producer.join().unwrap();
    }
}
