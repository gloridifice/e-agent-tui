use std::time::{Duration, Instant};

use crate::agent::{DelegatedStatus, DelegatedTask};

const CAPACITY: usize = 12;
const SETTLED_DISPLAY: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub(crate) struct AppTaskStrip(Vec<Entry>);

#[derive(Debug)]
struct Entry {
    id: String,
    task: DelegatedTask,
    expires: Option<Instant>,
}

impl AppTaskStrip {
    pub(crate) fn start(&mut self, id: String, label: String) {
        if self.0.iter().any(|entry| entry.id == id) {
            return;
        }
        if self.0.len() >= CAPACITY {
            let Some((oldest, _)) = self
                .0
                .iter()
                .enumerate()
                .filter_map(|(idx, entry)| Some((idx, entry.expires?)))
                .min_by_key(|&(_, expires)| expires)
            else {
                return;
            };
            self.0.remove(oldest);
        }
        let slot = (0..CAPACITY)
            .find(|slot| !self.0.iter().any(|entry| entry.task.slot == *slot))
            .expect("bounded task strip has an available slot");
        self.0.push(Entry {
            id,
            task: DelegatedTask {
                slot,
                label,
                status: DelegatedStatus::Running,
            },
            expires: None,
        });
    }

    pub(crate) fn settle(&mut self, id: &str, succeeded: bool, now: Instant) {
        if let Some(entry) = self
            .0
            .iter_mut()
            .find(|entry| entry.id == id && entry.expires.is_none())
        {
            entry.task.status = if succeeded {
                DelegatedStatus::Done
            } else {
                DelegatedStatus::Failed
            };
            entry.expires = Some(now + SETTLED_DISPLAY);
        }
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = &DelegatedTask> {
        self.0.iter().map(|entry| &entry.task)
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.0.iter().filter_map(|entry| entry.expires).min()
    }

    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let before = self.0.len();
        self.0
            .retain(|entry| entry.expires.is_none_or(|expires| expires > now));
        before != self.0.len()
    }
}
