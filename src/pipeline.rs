//! A single pending request replaces a FIFO. Workers publish only to the
//! generation that requested their output. Never hold a lock during I/O.
use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex},
};
struct State<I, O> {
    id: u64,
    request: Option<I>,
    result: Option<O>,
    closed: bool,
}
type Shared<I, O> = Arc<(Mutex<State<I, O>>, Condvar)>;
pub struct Latest<I, O>(Shared<I, O>);
pub struct Ticket<I, O> {
    shared: Shared<I, O>,
    id: u64,
    notify: fn(),
}
impl<I, O> Ticket<I, O> {
    pub fn cancelled(&self) -> bool {
        self.shared.0.lock().unwrap().id != self.id
    }
    /// Wait for navigation to settle. Superseding requests wake this worker immediately.
    pub fn settle(&self, delay: std::time::Duration) -> bool {
        let guard = self.shared.0.lock().unwrap();
        let (state, _) = self
            .shared
            .1
            .wait_timeout_while(guard, delay, |s| s.id == self.id && !s.closed)
            .unwrap();
        state.id == self.id && !state.closed
    }
    pub fn publish(&self, value: O) {
        let mut s = self.shared.0.lock().unwrap();
        if s.id == self.id && !s.closed {
            s.result = Some(value);
            drop(s);
            (self.notify)()
        }
    }
}
impl<I: Send + 'static, O: Send + 'static> Latest<I, O> {
    pub fn new(
        workers: usize,
        init: fn(),
        notify: fn(),
        work: impl Fn(I, &Ticket<I, O>) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new((
            Mutex::new(State {
                id: 0,
                request: None,
                result: None,
                closed: false,
            }),
            Condvar::new(),
        ));
        let work = Arc::new(work);
        for _ in 0..workers {
            let shared = shared.clone();
            let work = work.clone();
            std::thread::spawn(move || {
                init();
                loop {
                    let mut s = shared.0.lock().unwrap();
                    while !s.closed && s.request.is_none() {
                        s = shared.1.wait(s).unwrap()
                    }
                    if s.closed {
                        return;
                    }
                    let ticket = Ticket {
                        shared: shared.clone(),
                        id: s.id,
                        notify,
                    };
                    let item = s.request.take().unwrap();
                    drop(s);
                    work(item, &ticket);
                }
            });
        }
        Self(shared)
    }
    pub fn set(&self, item: Option<I>) {
        let mut s = self.0 .0.lock().unwrap();
        s.id = s.id.wrapping_add(1);
        s.request = item;
        s.result = None;
        drop(s);
        self.0 .1.notify_all();
    }
    pub fn take(&self) -> Option<O> {
        self.0 .0.lock().unwrap().result.take()
    }
}
impl<I, O> Drop for Latest<I, O> {
    fn drop(&mut self) {
        let mut s = self.0 .0.lock().unwrap();
        s.closed = true;
        s.id = s.id.wrapping_add(1);
        drop(s);
        self.0 .1.notify_all();
    }
}
pub struct Lru<K, V> {
    items: VecDeque<(K, V, usize)>,
    budget: usize,
    used: usize,
}
impl<K: PartialEq, V: Clone> Lru<K, V> {
    pub fn new(budget: usize) -> Self {
        Self {
            items: VecDeque::new(),
            budget,
            used: 0,
        }
    }
    pub fn get(&mut self, k: &K) -> Option<V> {
        let i = self.items.iter().position(|a| &a.0 == k)?;
        let x = self.items.remove(i)?;
        let value = x.1.clone();
        self.items.push_front(x);
        Some(value)
    }
    pub fn put(&mut self, k: K, v: V, size: usize) {
        if let Some(i) = self.items.iter().position(|a| a.0 == k) {
            self.used -= self.items.remove(i).unwrap().2
        }
        if size > self.budget {
            return;
        }
        while self.items.len() >= 12 || self.used + size > self.budget {
            self.used -= self.items.pop_back().unwrap().2;
        }
        self.used += size;
        self.items.push_front((k, v, size));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;
    #[test]
    fn burst_and_close() {
        let (tx, rx) = mpsc::channel();
        let (go, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let pipe = Latest::new(
            1,
            || {},
            || {},
            move |n, t| {
                tx.send(n).unwrap();
                if n == 0 {
                    gate.lock().unwrap().recv().unwrap()
                }
                t.publish(n)
            },
        );
        pipe.set(Some(0));
        assert_eq!(rx.recv().unwrap(), 0);
        for i in 1..=10000 {
            pipe.set(Some(i))
        }
        go.send(()).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), 10000);
        for _ in 0..500 {
            if let Some(n) = pipe.take() {
                assert_eq!(n, 10000);
                pipe.set(None);
                assert!(pipe.take().is_none());
                return;
            }
            std::thread::sleep(Duration::from_millis(1))
        }
        panic!("missing newest result")
    }
    #[test]
    fn budget_and_recency() {
        let mut c = Lru::new(8);
        c.put(1, "a", 4);
        c.put(2, "b", 4);
        assert_eq!(c.get(&1), Some("a"));
        c.put(3, "c", 4);
        assert!(c.get(&2).is_none());
        c.put(4, "d", 9);
        assert_eq!(c.used, 8);
        c.put(1, "updated", 3);
        assert_eq!(c.used, 7);
        assert_eq!(c.get(&1), Some("updated"));
    }
}

#[test]
fn out_of_order_and_close() {
    use std::sync::mpsc;
    use std::time::Duration;
    let (tx, rx) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let wait = Mutex::new(wait);
    let pipe = Latest::new(
        2,
        || {},
        || {},
        move |n: u32, t| {
            if n != 2 {
                tx.send(0).unwrap();
                wait.lock().unwrap().recv().unwrap();
            }
            t.publish(n);
            tx.send(n).unwrap()
        },
    );
    let next = || rx.recv_timeout(Duration::from_secs(3)).unwrap();
    pipe.set(Some(1));
    assert_eq!(next(), 0);
    pipe.set(Some(2));
    assert_eq!(next(), 2);
    release.send(()).unwrap();
    assert_eq!(next(), 1);
    assert_eq!(pipe.take(), Some(2));
    pipe.set(Some(3));
    assert_eq!(next(), 0);
    pipe.set(None);
    release.send(()).unwrap();
    assert_eq!(next(), 3);
    assert_eq!(pipe.take(), None)
}

#[test]
fn settle_cancel_wakes_worker() {
    use std::sync::mpsc;
    use std::time::Duration;
    let (tx, rx) = mpsc::channel();
    let pipe = Latest::<u32, ()>::new(
        1,
        || {},
        || {},
        move |n: u32, t| {
            tx.send(n).unwrap();
            if n == 1 {
                assert!(!t.settle(Duration::from_secs(30)))
            }
        },
    );
    pipe.set(Some(1));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), 1);
    pipe.set(Some(2));
    assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), 2);
}
