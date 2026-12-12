use super::clip::{Preview, preview};
use rust_clipboard::Payload;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

type Job = (u64, Arc<Payload>);
type Completed = (u64, Option<Preview>);

const CACHE_LIMIT: usize = 48;

#[derive(Default)]
struct State {
    waiting: VecDeque<Job>,
    ready: Vec<Completed>,
    active: Option<u64>,
    stopped: bool,
}

pub struct Thumbnails {
    state: Arc<(Mutex<State>, Condvar)>,
    worker: Option<JoinHandle<()>>,
    cache: VecDeque<Completed>,
}

impl Thumbnails {
    pub fn new(notify: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let background = Arc::clone(&state);
        let worker = thread::spawn(move || {
            let (lock, wake) = &*background;
            loop {
                let (id, payload) = {
                    let mut state = wake
                        .wait_while(lock.lock().unwrap(), |s| s.waiting.is_empty() && !s.stopped)
                        .unwrap();
                    if state.stopped {
                        break;
                    }
                    let (id, payload) = state.waiting.pop_front().unwrap();
                    state.active = Some(id);
                    (id, payload)
                };
                let result = preview(&payload);
                let mut state = lock.lock().unwrap();
                state.active = None;
                if state.stopped {
                    break;
                }
                state.ready.push((id, result));
                drop(state);
                notify();
            }
        });
        Self {
            state,
            worker: Some(worker),
            cache: VecDeque::new(),
        }
    }

    pub fn request(&self, jobs: VecDeque<Job>) {
        let (lock, wake) = &*self.state;
        let mut state = lock.lock().unwrap();
        state.waiting = jobs
            .into_iter()
            .filter(|(id, _)| {
                state.active != Some(*id) && !state.ready.iter().any(|(done, _)| done == id)
            })
            .collect();
        if !state.waiting.is_empty() {
            wake.notify_one();
        }
    }

    pub fn contains(&self, id: u64) -> bool {
        self.cache.iter().any(|(key, _)| *key == id)
    }

    pub fn get(&self, id: u64) -> Option<&Preview> {
        self.cache.iter().find(|(key, _)| *key == id)?.1.as_ref()
    }

    pub fn collect(&mut self, recently_used: &[u64]) -> Vec<u64> {
        let completed = std::mem::take(&mut self.state.0.lock().unwrap().ready);

        // Keep thumbnails around the viewport even when older results arrive after a fast scroll.
        self.cache
            .make_contiguous()
            .sort_by_key(|(id, _)| !recently_used.contains(id));

        let mut changed = Vec::with_capacity(completed.len());
        for item in completed {
            let id = item.0;
            if !self.contains(id) {
                changed.push(id);
                self.cache.push_front(item);
            }
        }
        self.cache.truncate(CACHE_LIMIT);
        changed
    }
}

impl Drop for Thumbnails {
    fn drop(&mut self) {
        let (lock, wake) = &*self.state;
        let mut state = lock.lock().unwrap();
        state.stopped = true;
        state.waiting.clear();
        wake.notify_one();
        drop(state);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
