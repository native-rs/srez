use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_ENTRY: usize = 24 * 1024 * 1024;
pub const MAX_HISTORY: usize = 72 * 1024 * 1024;
const MAX_ITEMS: usize = 180;
const MAX_PINNED: usize = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Text,
    Html,
    Rtf,
    Files,
    Png,
    DibV5,
    Dib,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Format {
    pub kind: Kind,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Payload(pub Vec<Format>);

impl Payload {
    pub fn format(&self, kind: Kind) -> Option<&[u8]> {
        self.0
            .iter()
            .find(|f| f.kind == kind)
            .map(|f| f.bytes.as_slice())
    }

    pub fn size(&self) -> usize {
        self.0.iter().map(|f| f.bytes.len()).sum()
    }

    pub fn category(&self) -> Kind {
        for kind in [Kind::Files, Kind::Png, Kind::DibV5, Kind::Dib] {
            if self.format(kind).is_some() {
                return kind;
            }
        }
        Kind::Text
    }

    pub fn label(&self) -> String {
        match self.category() {
            Kind::Files => {
                let paths = self.files();
                let first = paths
                    .first()
                    .map_or("Файлы", |s| s.rsplit(['\\', '/']).next().unwrap_or(s));
                if paths.len() <= 1 {
                    first.into()
                } else {
                    format!("{first} и ещё {}", paths.len() - 1)
                }
            }
            Kind::Png | Kind::Dib | Kind::DibV5 => "Изображение".into(),
            _ => self.format(Kind::Text).map_or_else(
                || "Форматированный текст".into(),
                |bytes| {
                    decode_wide(bytes)
                        .split('\0')
                        .next()
                        .unwrap_or_default()
                        .into()
                },
            ),
        }
    }

    pub fn files(&self) -> Vec<String> {
        let Some(data) = self.format(Kind::Files) else {
            return Vec::new();
        };
        if data.len() < 20 {
            return Vec::new();
        }
        let start = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        let Some(body) = data.get(start..) else {
            return Vec::new();
        };
        let list = if data[16..20] == [0, 0, 0, 0] {
            String::from_utf8_lossy(body).into_owned()
        } else {
            decode_wide(body)
        };
        list.split('\0')
            .take_while(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

fn decode_wide(bytes: &[u8]) -> String {
    String::from_utf16_lossy(
        &bytes
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect::<Vec<_>>(),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub pinned: bool,
    pub timestamp: u64,
    pub payload: Arc<Payload>,
    pub label: String,
    // Keep a searchable copy of file names and paths, since the preview is abbreviated.
    search: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    pub entries: Vec<Entry>,
    next_id: u64,
}

impl History {
    pub fn record(&mut self, payload: Payload) -> u64 {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let entry = if let Some(index) = self.entries.iter().position(|e| *e.payload == payload) {
            let mut entry = self.entries.remove(index);
            entry.timestamp = timestamp;
            entry
        } else {
            self.next_id += 1;
            let label = payload.label();
            let mut search = label.to_lowercase();
            if payload.category() == Kind::Files {
                for path in payload.files() {
                    search.push('\n');
                    search.push_str(&path.to_lowercase());
                }
            }
            Entry {
                id: self.next_id,
                pinned: false,
                timestamp,
                payload: Arc::new(payload),
                label,
                search,
            }
        };
        let id = entry.id;
        self.entries.insert(0, entry);
        self.trim();
        id
    }

    fn trim(&mut self) {
        let mut bytes = self
            .entries
            .iter()
            .filter(|e| e.pinned)
            .map(|e| e.payload.size())
            .sum::<usize>();
        let mut count = self.entries.iter().filter(|e| e.pinned).count();
        self.entries.retain(|entry| {
            if entry.pinned {
                return true;
            }
            let size = entry.payload.size();
            if count >= MAX_ITEMS || bytes + size > MAX_HISTORY {
                return false;
            }
            count += 1;
            bytes += size;
            true
        });
    }

    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let pinned = self.entries.iter().filter(|e| e.pinned).count();
        let bytes = self
            .entries
            .iter()
            .filter(|e| e.pinned)
            .map(|e| e.payload.size())
            .sum::<usize>();
        let Some(entry) = self.entries.iter_mut().find(|e| e.id == id) else {
            return false;
        };
        if !entry.pinned
            && (pinned >= MAX_PINNED || bytes + entry.payload.size() > MAX_HISTORY - MAX_ENTRY)
        {
            return false;
        }
        entry.pinned = !entry.pinned;
        true
    }

    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|e| e.id != id);
    }

    pub fn clear_unpinned(&mut self) {
        self.entries.retain(|e| e.pinned);
    }

    pub fn matches<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Entry> {
        let query = query.trim().to_lowercase();
        self.entries
            .iter()
            .filter(move |entry| entry.search.contains(&query))
    }
}
