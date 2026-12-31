//! Clipboard history storage: JSON index + PNG files for images, in %LOCALAPPDATA%\BOX2\Clipply.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Content {
    Text(String),
    Image {
        width: u32,
        height: u32,
        /// only present in memory until written to disk
        #[serde(skip)]
        rgba: Option<Vec<u8>>,
        /// recognises the same picture copied twice (0: saved by an older version)
        #[serde(default)]
        hash: u64,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub content: Content,
    pub secs: u64,
    pub pinned: bool,
}
impl Item {
    pub fn time(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.secs)
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub keep_images: bool,
    pub max_items: usize,
    pub paused: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Settings { keep_images: true, max_items: 200, paused: false }
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    next_id: u64,
    items: Vec<Item>,
    settings: Settings,
}

pub struct Store {
    pub dir: PathBuf,
    pub items: Vec<Item>, // newest first
    pub settings: Settings,
    next_id: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Store {
    pub fn load(dir: PathBuf) -> Store {
        let file = dir.join("history.json");
        let saved: Saved = match std::fs::read(&file).map(|b| serde_json::from_slice(&b)) {
            Ok(Ok(s)) => s,
            Ok(Err(_)) => {
                // unreadable: set aside, never written over
                let _ = std::fs::rename(&file, dir.join("history.damaged.json"));
                Saved::default()
            }
            Err(_) => Saved::default(),
        };
        let _ = std::fs::create_dir_all(dir.join("images"));
        Store { dir, items: saved.items, settings: saved.settings, next_id: saved.next_id.max(1) }
    }

    pub fn save(&self) {
        let s = Saved { next_id: self.next_id, items: self.items.clone(), settings: self.settings.clone() };
        let tmp = self.dir.join("history.json.tmp");
        if std::fs::write(&tmp, serde_json::to_vec(&s).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(tmp, self.dir.join("history.json"));
        }
    }

    pub fn image_path(&self, id: u64) -> PathBuf {
        self.dir.join("images").join(format!("{id}.png"))
    }
    pub fn thumb_path(&self, id: u64) -> PathBuf {
        self.dir.join("images").join(format!("{id}-thumb.png"))
    }

    fn same(a: &Content, b: &Content) -> bool {
        match (a, b) {
            (Content::Text(x), Content::Text(y)) => x == y,
            (Content::Image { hash: x, .. }, Content::Image { hash: y, .. }) => x == y && *x != 0,
            _ => false,
        }
    }

    pub fn add(&mut self, mut c: Content) {
        if let Content::Image { width, height, rgba: Some(px), hash } = &mut c {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            (*width, *height, &*px).hash(&mut h);
            *hash = h.finish().max(1);
        }
        // Same thing copied again: move it to the top instead of duplicating.
        if let Some(pos) = self.items.iter().position(|i| Self::same(&i.content, &c)) {
            let mut it = self.items.remove(pos);
            it.secs = now();
            self.items.insert(0, it);
            self.save();
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        if let Content::Image { width, height, rgba, .. } = &mut c {
            let Some(px) = rgba.take() else { return };
            if image::save_buffer(self.image_path(id), &px, *width, *height, image::ExtendedColorType::Rgba8).is_err() {
                return;
            }
            if let Some(buf) = image::RgbaImage::from_raw(*width, *height, px) {
                let th = image::DynamicImage::ImageRgba8(buf).thumbnail(240, 150);
                let _ = th.save(self.thumb_path(id));
            }
        }
        self.items.insert(0, Item { id, content: c, secs: now(), pinned: false });
        self.trim();
        self.save();
    }

    /// Keeps at most `max_items` unpinned entries.
    pub fn trim(&mut self) {
        let mut unpinned = 0;
        let max = self.settings.max_items;
        let mut drop_ids = vec![];
        self.items.retain(|i| {
            if i.pinned {
                return true;
            }
            unpinned += 1;
            if unpinned > max {
                drop_ids.push(i.id);
                false
            } else {
                true
            }
        });
        for id in drop_ids {
            self.delete_files(id);
        }
    }

    fn delete_files(&self, id: u64) {
        let _ = std::fs::remove_file(self.image_path(id));
        let _ = std::fs::remove_file(self.thumb_path(id));
    }

    pub fn remove(&mut self, id: u64) {
        self.items.retain(|i| i.id != id);
        self.delete_files(id);
        self.save();
    }

    pub fn toggle_pin(&mut self, id: u64) {
        if let Some(i) = self.items.iter_mut().find(|i| i.id == id) {
            i.pinned = !i.pinned;
        }
        self.save();
    }

    /// Moves an item to the top (it was just used again).
    pub fn bump(&mut self, id: u64) {
        if let Some(pos) = self.items.iter().position(|i| i.id == id) {
            let mut it = self.items.remove(pos);
            it.secs = now();
            self.items.insert(0, it);
            self.save();
        }
    }

    pub fn clear_unpinned(&mut self) {
        let ids: Vec<u64> = self.items.iter().filter(|i| !i.pinned).map(|i| i.id).collect();
        for id in &ids {
            self.delete_files(*id);
        }
        self.items.retain(|i| i.pinned);
        self.save();
    }

    /// filter: 0 all, 1 text, 2 images, 3 pinned. Pinned items come first.
    pub fn filtered(&self, q: &str, filter: i32) -> Vec<&Item> {
        let q = q.trim().to_lowercase();
        let mut v: Vec<&Item> = self
            .items
            .iter()
            .filter(|i| match filter {
                1 => matches!(i.content, Content::Text(_)),
                2 => matches!(i.content, Content::Image { .. }),
                3 => i.pinned,
                _ => true,
            })
            .filter(|i| q.is_empty() || matches!(&i.content, Content::Text(t) if t.to_lowercase().contains(&q)))
            .collect();
        v.sort_by_key(|i| !i.pinned);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_rules() {
        let dir = std::env::temp_dir().join(format!("clipply-{}", std::process::id()));
        let mut s = Store::load(dir.clone());
        s.settings.max_items = 3;
        for t in ["un", "deux", "trois", "quatre"] {
            s.add(Content::Text(t.into()));
        }
        assert_eq!(s.items.len(), 3);
        s.add(Content::Text("deux".into()));
        assert!(matches!(&s.items[0].content, Content::Text(t) if t == "deux"));
        assert_eq!(s.items.len(), 3);
        let id = s.items[2].id;
        s.toggle_pin(id);
        s.add(Content::Image { width: 2, height: 2, rgba: Some(vec![255; 16]), hash: 0 });
        let n = s.items.len();
        s.add(Content::Image { width: 2, height: 2, rgba: Some(vec![255; 16]), hash: 0 });
        assert_eq!(s.items.len(), n, "the same picture is not kept twice");
        assert!(s.image_path(s.items[0].id).exists());
        assert!(s.items.iter().any(|i| i.id == id), "pinned survives trimming");
        assert_eq!(s.filtered("", 3).len(), 1);
        assert_eq!(s.filtered("deu", 0).len(), 1);
        s.clear_unpinned();
        assert_eq!(s.items.len(), 1);
        let again = Store::load(dir.clone());
        assert_eq!(again.items.len(), 1);
        std::fs::write(dir.join("history.json"), b"{ broken").unwrap();
        assert_eq!(Store::load(dir.clone()).items.len(), 0);
        assert!(dir.join("history.damaged.json").exists());
        std::fs::remove_dir_all(dir).ok();
    }
}
