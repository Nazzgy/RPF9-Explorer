//! Compact, immutable name index. No cache or file writes at runtime.
use anyhow::{Result, ensure};
use std::io::Read;
use vicerpf_core::hash::name64;

#[derive(Default)]
pub struct Names {
    text: String,
    entries: Vec<(u64, u32, u32)>,
}
impl Names {
    pub fn bundled() -> Result<Self> {
        let data = include_bytes!(concat!(env!("OUT_DIR"), "/names.z"));
        let mut text = String::new();
        flate2::read::ZlibDecoder::new(&data[..])
            .take((128 << 20) + 1)
            .read_to_string(&mut text)?;
        Self::parse(&text)
    }
    pub fn parse(source: &str) -> Result<Self> {
        ensure!(source.len() <= 128 << 20, "Vocabulary exceeds 128 MiB");
        let mut text = String::with_capacity(source.len());
        let mut entries = Vec::new();
        for line in source.trim_start_matches('\u{feff}').lines() {
            if line.len() > 1024 {
                continue;
            }
            let word = line.trim().to_lowercase();
            if word.is_empty()
                || word.starts_with("//")
                || word.contains(".rpf/")
                || word
                    .chars()
                    .any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
                || (word.len() == 16 && word.bytes().all(|b| b.is_ascii_hexdigit()))
                || word.split('/').any(|p| matches!(p, "" | "." | ".."))
            {
                continue;
            }
            ensure!(entries.len() < 4_000_000, "Too many names");
            let start = text.len() as u32;
            text.push_str(&word);
            entries.push((name64(&word), start, text.len() as u32));
        }
        entries.sort_unstable_by_key(|r| r.0);
        // Keep duplicate spellings once, discard ambiguous collisions.
        if entries.windows(2).any(|w| w[0].0 == w[1].0) {
            let mut unique = Vec::with_capacity(entries.len());
            for group in entries.chunk_by(|a, b| a.0 == b.0) {
                let (_, a, b) = group[0];
                if group
                    .iter()
                    .all(|&(_, i, j)| text[i as usize..j as usize] == text[a as usize..b as usize])
                {
                    unique.push(group[0]);
                }
            }
            entries = unique;
        }
        Ok(Self { text, entries })
    }
    pub fn get(&self, key: u64) -> Option<&str> {
        let i = self.entries.binary_search_by_key(&key, |x| x.0).ok()?;
        let (_, a, b) = self.entries[i];
        self.text.get(a as usize..b as usize)
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
