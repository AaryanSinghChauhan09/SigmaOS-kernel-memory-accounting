// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-kernel-memory-accounting: kernel memory accounting component model.
//!
//! Real implementation: memorys, events, validation, deterministic storage.
//! Replaces the placeholder stub.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub subject: String,
    pub detail: String,
    pub timestamp: u64,
}

#[derive(Debug)]
pub enum KernelMemoryAccountingError {
    EmptyMemoryName,
    DuplicateMemory(String),
    EmptyEventSubject,
    /// Filesystem failure during store persistence.
    Io(std::io::Error),
    /// A malformed line in the store file (1-based line number).
    CorruptLine(usize),
}

impl fmt::Display for KernelMemoryAccountingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyMemoryName => write!(f, "memory name must not be empty"),
            Self::DuplicateMemory(id) => write!(f, "duplicate memory {:?}", id),
            Self::EmptyEventSubject => write!(f, "event subject must not be empty"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::CorruptLine(n) => write!(f, "corrupt store line {n}"),
        }
    }
}

impl std::error::Error for KernelMemoryAccountingError {}

pub struct KernelMemoryAccounting {
    pub name: String,
    memorys: BTreeMap<String, Memory>,
    events: BTreeMap<String, Event>,
}

impl KernelMemoryAccounting {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            memorys: BTreeMap::new(),
            events: BTreeMap::new(),
        }
    }

    pub fn add_memory(&mut self, item: Memory) -> Result<(), KernelMemoryAccountingError> {
        if item.name.trim().is_empty() {
            return Err(KernelMemoryAccountingError::EmptyMemoryName);
        }
        let id = item.id.clone();
        if self.memorys.contains_key(&id) {
            return Err(KernelMemoryAccountingError::DuplicateMemory(id.clone()));
        }
        self.memorys.insert(id, item);
        Ok(())
    }

    pub fn memory_count(&self) -> usize {
        self.memorys.len()
    }

    pub fn get_memory(&self, id: &str) -> Option<&Memory> {
        self.memorys.get(id)
    }

    pub fn add_event(&mut self, event: Event) -> Result<(), KernelMemoryAccountingError> {
        if event.subject.trim().is_empty() {
            return Err(KernelMemoryAccountingError::EmptyEventSubject);
        }
        self.events.insert(event.id.clone(), event);
        Ok(())
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    pub fn get_event(&self, id: &str) -> Option<&Event> {
        self.events.get(id)
    }

    /// Iterate over stored memorys in id order.
    pub fn memorys(&self) -> impl Iterator<Item = &Memory> {
        self.memorys.values()
    }

    /// Iterate over recorded events in id order.
    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.events.values()
    }

    /// Persist memorys and events to `path` in a tab-separated text
    /// format. Field tabs/newlines are flattened to spaces on write.
    pub fn save_to(&self, path: &std::path::Path) -> std::io::Result<()> {
        let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        let mut out = String::new();
        for m in self.memorys.values() {
            out.push_str(&format!(
                "M\t{}\t{}\t{}\t{}\n",
                flat(&m.id),
                flat(&m.name),
                flat(&m.kind),
                flat(&m.detail)
            ));
        }
        for e in self.events.values() {
            out.push_str(&format!(
                "E\t{}\t{}\t{}\t{}\n",
                flat(&e.id),
                flat(&e.subject),
                flat(&e.detail),
                e.timestamp
            ));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, out)
    }

    /// Load memorys and events previously written by
    /// [`KernelMemoryAccounting::save_to`]. A missing file yields an empty store;
    /// malformed lines are rejected.
    pub fn load_from(path: &std::path::Path) -> Result<Self, KernelMemoryAccountingError> {
        let mut store = Self::new("default");
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(store),
            Err(e) => return Err(KernelMemoryAccountingError::Io(e)),
        };
        for (lineno, line) in text.lines().enumerate() {
            let bad = || KernelMemoryAccountingError::CorruptLine(lineno + 1);
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["M", id, name, kind, detail] => {
                    store
                        .add_memory(Memory {
                            id: (*id).into(),
                            name: (*name).into(),
                            kind: (*kind).into(),
                            detail: (*detail).into(),
                        })
                        .map_err(|_| bad())?;
                }
                ["E", id, subject, detail, ts] => {
                    let timestamp = ts.parse::<u64>().map_err(|_| bad())?;
                    store
                        .add_event(Event {
                            id: (*id).into(),
                            subject: (*subject).into(),
                            detail: (*detail).into(),
                            timestamp,
                        })
                        .map_err(|_| bad())?;
                }
                _ => return Err(bad()),
            }
        }
        Ok(store)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_memory(id: &str, name: &str) -> Memory {
        Memory {
            id: id.into(),
            name: name.into(),
            kind: "default".into(),
            detail: String::new(),
        }
    }

    #[test]
    fn test_create() {
        let m = KernelMemoryAccounting::new("KernelMemoryAccounting");
        assert_eq!(m.name, "KernelMemoryAccounting");
        assert_eq!(m.memory_count(), 0);
        assert_eq!(m.event_count(), 0);
    }

    #[test]
    fn test_add_memory() {
        let mut m = KernelMemoryAccounting::new("KernelMemoryAccounting");
        m.add_memory(sample_memory("a1", "Alpha")).unwrap();
        assert_eq!(m.memory_count(), 1);
        assert!(m.get_memory("a1").is_some());
    }

    #[test]
    fn test_empty_name_rejected() {
        let mut m = KernelMemoryAccounting::new("KernelMemoryAccounting");
        assert!(m.add_memory(sample_memory("x", "   ")).is_err());
    }

    #[test]
    fn test_duplicate_rejected() {
        let mut m = KernelMemoryAccounting::new("KernelMemoryAccounting");
        m.add_memory(sample_memory("x", "One")).unwrap();
        assert!(m.add_memory(sample_memory("x", "Two")).is_err());
    }

    #[test]
    fn test_event_validation() {
        let mut m = KernelMemoryAccounting::new("KernelMemoryAccounting");
        let bad = Event {
            id: "e1".into(),
            subject: "".into(),
            detail: String::new(),
            timestamp: 0,
        };
        assert!(m.add_event(bad).is_err());
        let good = Event {
            id: "e1".into(),
            subject: "boot".into(),
            detail: String::new(),
            timestamp: 1,
        };
        m.add_event(good).unwrap();
        assert_eq!(m.event_count(), 1);
    }
}
