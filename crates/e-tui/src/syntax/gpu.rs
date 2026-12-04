use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
};

use gpu_lexer_ratatui::{Error, Highlighter, TokenSpan};
use tokio::sync::Notify;

use super::PendingHighlight;

const QUEUE_LIMIT: usize = 64;
const CACHE_ENTRIES: usize = 128;
const CACHE_BYTES: usize = 8 * 1024 * 1024;

static WORKER: OnceLock<Option<Worker>> = OnceLock::new();

struct Worker {
    sender: mpsc::SyncSender<Arc<str>>,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    cache: Mutex<Cache>,
    changed: Notify,
}

#[derive(Default)]
struct Cache {
    pending: HashMap<Arc<str>, PendingHighlight>,
    ready: HashMap<Arc<str>, Entry>,
    clock: u64,
    bytes: usize,
    disabled: bool,
}

struct Entry {
    tokens: Option<Arc<[TokenSpan]>>,
    used: u64,
    bytes: usize,
}

pub(super) fn start() {
    WORKER.get_or_init(|| {
        let shared = Arc::new(Shared::default());
        let (sender, receiver) = mpsc::sync_channel(QUEUE_LIMIT);
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("syntax-highlight".into())
            .spawn(move || {
                let _ = std::panic::catch_unwind(|| run(&receiver, &worker));
                let mut cache = worker.cache.lock().unwrap();
                cache.disabled = true;
                for (_, done) in cache.pending.drain() {
                    done.0.store(true, Ordering::Release);
                }
                drop(cache);
                worker.changed.notify_one();
            })
            .ok()?;
        Some(Worker { sender, shared })
    });
}

pub(super) async fn changed() {
    if let Some(Some(worker)) = WORKER.get() {
        worker.shared.changed.notified().await;
    } else {
        std::future::pending::<()>().await;
    }
}

pub(super) fn lookup(
    source: &str,
    pending: &mut Vec<PendingHighlight>,
) -> Option<Arc<[TokenSpan]>> {
    let worker = WORKER.get()?.as_ref()?;
    let mut cache = worker.shared.cache.lock().unwrap();
    cache.clock += 1;
    let now = cache.clock;
    if let Some(entry) = cache.ready.get_mut(source) {
        entry.used = now;
        return entry.tokens.clone();
    }
    if cache.disabled {
        return None;
    }
    if let Some(done) = cache.pending.get(source) {
        pending.push(done.clone());
    } else {
        let source: Arc<str> = source.into();
        if worker.sender.try_send(Arc::clone(&source)).is_ok() {
            let done = PendingHighlight(Arc::new(AtomicBool::new(false)));
            cache.pending.insert(source, done.clone());
            pending.push(done);
        }
    }
    None
}

fn run(receiver: &mpsc::Receiver<Arc<str>>, shared: &Shared) {
    let Ok(mut source) = receiver.recv() else {
        return;
    };
    let Ok(mut lexer) = Highlighter::new() else {
        return;
    };
    loop {
        let tokens = match lexer.classify(&source) {
            Ok(tokens) => Some(Arc::from(tokens)),
            Err(Error::TooManyParts) => None,
            Err(_) => return,
        };
        {
            let mut cache = shared.cache.lock().unwrap();
            let done = cache.pending.remove(&source);
            cache.insert(source, tokens);
            if let Some(done) = done {
                done.0.store(true, Ordering::Release);
            }
        }
        shared.changed.notify_one();
        let Ok(next) = receiver.recv() else {
            return;
        };
        source = next;
    }
}

impl Cache {
    fn insert(&mut self, source: Arc<str>, tokens: Option<Arc<[TokenSpan]>>) {
        let bytes = source.len() + tokens.as_deref().map_or(0, std::mem::size_of_val);
        if bytes > CACHE_BYTES {
            return;
        }
        while self.bytes + bytes > CACHE_BYTES || self.ready.len() >= CACHE_ENTRIES {
            let oldest = self.ready.iter().min_by_key(|(_, entry)| entry.used);
            let Some(oldest) = oldest.map(|(key, _)| Arc::clone(key)) else {
                break;
            };
            if let Some(entry) = self.ready.remove(&oldest) {
                self.bytes -= entry.bytes;
            }
        }
        self.clock += 1;
        self.bytes += bytes;
        self.ready.insert(
            source,
            Entry {
                tokens,
                used: self.clock,
                bytes,
            },
        );
    }
}
