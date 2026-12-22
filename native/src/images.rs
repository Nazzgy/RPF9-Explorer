//! Selection-scoped image lookup. ZTD names and TTPF hashes have separate
//! namespaces; only external model references go through the EDUP table.
mod pixels;
#[cfg(test)]
mod tests;

use crate::types::{ImageData, Resource, Texture};
use anyhow::{Context, Result, bail, ensure};
use bcpack::{bc1, format::Mode, ttpf};
use pixels::{Layout, Level, Surface};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

fn bytes<const N: usize>(data: &[u8], pos: usize) -> Result<[u8; N]> {
    data.get(pos..pos + N)
        .and_then(|b| b.try_into().ok())
        .context("Truncated texture data")
}
fn u16_at(data: &[u8], pos: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(bytes(data, pos)?) as usize)
}
fn u32_at(data: &[u8], pos: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(bytes(data, pos)?))
}
fn u64_at(data: &[u8], pos: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(bytes(data, pos)?))
}
fn pointer(data: &[u8], pos: usize, base: u64, length: usize) -> Result<usize> {
    let offset = u64_at(data, pos)?.wrapping_sub(base);
    ensure!(offset < length as u64, "Invalid texture pointer");
    Ok(offset as usize)
}

struct Dictionary {
    resource: Resource,
    addresses: HashMap<u64, usize>,
}

impl Dictionary {
    fn parse(resource: Resource) -> Result<(Self, Vec<Texture>)> {
        let size = resource.virtual_size;
        let b = resource
            .bytes
            .get(..size)
            .context("Invalid ZTD virtual size")?;
        ensure!(size >= 64, "Truncated ZTD");
        let count = u16_at(b, 56)?;
        ensure!(
            count == u16_at(b, 40)? && count <= 4096,
            "Invalid ZTD table counts"
        );
        let mut addresses = HashMap::with_capacity(count);
        let mut items = Vec::with_capacity(count);
        if count > 0 {
            let ptr = |at| pointer(b, at, 0x50000000, size);
            let keys = ptr(32)?;
            let pointers = ptr(48)?;
            for i in 0..count {
                let key = u64::from(u32_at(b, keys + 4 * i)?);
                let desc = ptr(pointers + 8 * i)?;
                ensure!(desc + 67 <= size, "Truncated texture descriptor");
                ensure!(
                    addresses.insert(key, desc).is_none(),
                    "Duplicate dictionary texture ID"
                );
                let mut name = format!("{key:08x}");
                if u64_at(b, desc + 48)? != 0 {
                    let start = ptr(desc + 48)? + 8;
                    if let Some(text) = b.get(start..(start + 1024).min(size))
                        && let Some(n) = text.iter().position(|&x| x == 0)
                        && n > 0
                    {
                        name = String::from_utf8_lossy(&text[..n]).into_owned();
                    }
                }
                items.push(Texture {
                    key,
                    name,
                    roles: vec![],
                });
            }
        }
        Ok((
            Self {
                resource,
                addresses,
            },
            items,
        ))
    }

    fn read(&self, key: u64, limit: u32, layer: u32) -> Result<ImageData> {
        let d = *self
            .addresses
            .get(&key)
            .context("Missing dictionary texture")?;
        let (b, physical) = self.resource.bytes.split_at(self.resource.virtual_size);
        ensure!(
            b[d + 64] == 5 && matches!(b[d + 62], 1 | 3),
            "Unsupported embedded texture layout"
        );
        let surf = Surface {
            width: u16_at(b, d + 56)?,
            height: u16_at(b, d + 58)?,
            layers: u16_at(b, d + 60)?,
            volume: b[d + 62] == 3,
            format: b[d + 63] as u32,
            mode: 1,
            mips: b[d + 66] as u32,
            non_tail: 0,
        };
        let start = pointer(b, d + 24, 0x60000000, physical.len())?;
        let size = u32_at(b, d + 8)? as usize * u16_at(b, d + 12)?;
        let data = physical
            .get(start..start + size)
            .context("Truncated embedded texture")?;
        let level = surf.level(limit, layer, Layout::Dictionary, size)?;
        let selected = data
            .get(level.offset..level.offset + level.length)
            .context("Truncated embedded mip")?;
        preview(&surf, &level, selected, limit, "Embedded".into())
    }
}

fn preview(
    s: &Surface,
    level: &Level,
    raw: &[u8],
    limit: u32,
    source: String,
) -> Result<ImageData> {
    let mut rgba = level.decode(raw, s.format)?;
    let (mut width, mut height) = (level.width, level.height);
    let extent = width.max(height);
    let limit = limit.min(4096) as usize;
    if extent > limit {
        // No sufficiently small mip: decimate in place, preserving RGB under alpha.
        let small = |v: usize| {
            ((v * limit) as f64 / extent as f64)
                .round_ties_even()
                .max(1.) as usize
        };
        let (w, h) = (small(width), small(height));
        for y in 0..h {
            for x in 0..w {
                let p = (y * extent / limit * width + x * extent / limit) * 4;
                rgba.copy_within(p..p + 4, (y * w + x) * 4);
            }
        }
        rgba.truncate(w * h * 4);
        rgba.shrink_to_fit();
        (width, height) = (w, h);
    }
    Ok(ImageData {
        rgba,
        width: width as u32,
        height: height as u32,
        original_width: s.width as u32,
        original_height: s.height as u32,
        layers: s.layers as u32,
        format: s.format_name()?.into(),
        source,
    })
}

struct Store {
    path: PathBuf,
    file: ttpf::Store,
    index: Vec<ttpf::Texture>,
    starts: Vec<u64>,
    last: Option<(usize, Vec<u8>)>,
}

impl Store {
    fn open(path: &Path) -> Result<Self> {
        // Bound both untrusted counts before the library materializes their tables.
        let mut input = File::open(path)?;
        let mut header = [0; 24];
        input.read_exact(&mut header)?;
        ensure!(
            &header[..4] == b"RDS5" && (2..=4_000_000).contains(&u32_at(&header, 4)?),
            "Invalid RDS5 header"
        );
        input.seek(SeekFrom::Start(u32_at(&header, 16)? as u64 * 256))?;
        input.read_exact(&mut header[..16])?;
        ensure!(
            &header[..4] == b"ETPF" && u32_at(&header, 8)? <= 1_000_000,
            "Invalid ETPF header"
        );
        let file = ttpf::Store::open(path)?;
        let mut index = file.textures()?;
        if !index.is_sorted_by_key(|t| t.hash) {
            index.sort_unstable_by_key(|t| t.hash);
        }
        let mut starts: Vec<_> = index.iter().map(|t| t.vstart).collect();
        starts.sort_unstable();
        Ok(Self {
            path: path.to_owned(),
            file,
            index,
            starts,
            last: None,
        })
    }

    fn span(&mut self, offset: u64, length: usize) -> Result<Vec<u8>> {
        static WINDOW: LazyLock<bc1::Window> = LazyLock::new(bc1::Window::default_table);
        static QUADS: LazyLock<bc1::QuadTable> = LazyLock::new(bc1::QuadTable::default_table);
        ensure!(
            length > 0 && length <= 128 << 20,
            "Oversized texture allocation"
        );
        let spans = self.file.locate(offset, offset + length as u64)?;
        let mut out = Vec::with_capacity(length);
        for (i, from, to) in spans {
            if self.last.as_ref().map(|x| x.0) != Some(i) {
                let c = &self.file.chunks[i];
                ensure!(
                    c.file_len <= 16 << 20 && c.vlen <= 16 << 20,
                    "Oversized texture chunk"
                );
                let decoded = if let Some(mode) = Mode::from_codec(c.codec) {
                    let size = c.vlen as usize;
                    ensure!(
                        size.is_multiple_of(mode.block_bytes()),
                        "Invalid BC chunk size"
                    );
                    let raw = self.file.chunk_bytes(i, true)?;
                    bcpack::decode_chunk(mode, &raw, size / mode.block_bytes(), &WINDOW, &QUADS)
                        .map_err(|e| anyhow::anyhow!("BCPack decode error: {e}"))?
                        .blocks
                } else {
                    self.file.plain_chunk(i)?
                };
                ensure!(decoded.len() as u64 == c.vlen, "Incomplete texture page");
                self.last = Some((i, decoded));
            }
            out.extend_from_slice(&self.last.as_ref().unwrap().1[from as usize..to as usize]);
        }
        Ok(out)
    }

    fn read(&mut self, i: usize, limit: u32, layer: u32) -> Result<ImageData> {
        let t = &self.index[i];
        let end = self
            .starts
            .get(self.starts.partition_point(|&start| start <= t.vstart))
            .copied()
            .unwrap_or(self.file.vsize);
        let cube = t.is_cube();
        let base = if cube {
            let at = self.file.chunks.partition_point(|c| c.vstart < t.vstart);
            self.file
                .chunks
                .get(at + (t.tile_mode - 9) as usize)
                .context("Missing cube snapshot")?
                .vstart
        } else {
            t.vstart
        };
        let capacity = end.checked_sub(base).context("Invalid texture extent")? as usize;
        let surf = Surface {
            width: t.width as usize,
            height: t.height as usize,
            layers: t.array_size as usize,
            format: t.dxgi,
            mode: if cube { 1 } else { t.tile_mode },
            mips: t.mips,
            non_tail: t.non_tail,
            volume: t.dimension == 3,
        };
        let layout = if cube { Layout::Cube } else { Layout::Store };
        let level = surf.level(limit, layer, layout, capacity)?;
        let raw = self.span(base + level.offset as u64, level.length)?;
        preview(
            &surf,
            &level,
            &raw,
            limit,
            self.path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        )
    }
}

fn aliases(data: &[u8]) -> Result<HashMap<u64, u64>> {
    ensure!(data.starts_with(b"EDUP"), "No duplicate table");
    let n = u32_at(data, 4)? as usize;
    ensure!(
        n <= 4_000_000 && 8 + n * 16 <= data.len(),
        "Invalid duplicate table"
    );
    (0..n)
        .map(|i| Ok((u64_at(data, 8 + i * 16)?, u64_at(data, 16 + i * 16)?)))
        .collect()
}

#[derive(Default)]
pub struct Images {
    stores: Vec<Store>,
    aliases: HashMap<u64, u64>,
    dictionary: Option<Dictionary>,
    active: Option<usize>,
    palette: Option<Vec<[u8; 3]>>,
    last_store: Option<usize>,
}

impl Images {
    pub fn new(stores: Vec<PathBuf>, duplicates: Option<&[u8]>) -> Self {
        Self {
            stores: stores
                .iter()
                .filter_map(|path| Store::open(path).ok())
                .collect(),
            aliases: duplicates
                .and_then(|data| aliases(data).ok())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    pub fn clear(&mut self) {
        self.active = None;
        self.dictionary = None;
    }

    pub fn dictionary(&mut self, resource: Resource) -> Result<Vec<Texture>> {
        self.clear();
        let (dict, items) = Dictionary::parse(resource)?;
        self.dictionary = Some(dict);
        Ok(items)
    }

    pub fn store(&mut self, path: &Path) -> Result<Vec<Texture>> {
        self.clear();
        let i = match self.stores.iter().position(|s| s.path == path) {
            Some(i) => i,
            None => {
                self.stores.push(Store::open(path)?);
                self.stores.len() - 1
            }
        };
        self.active = Some(i);
        Ok(self.stores[i]
            .index
            .iter()
            .map(|t| Texture {
                key: t.hash,
                name: format!("{:016x}", t.hash),
                roles: vec![],
            })
            .collect())
    }

    pub fn read(&mut self, key: u64, limit: u32, layer: u32) -> Result<ImageData> {
        if let Some(dict) = &self.dictionary {
            return dict.read(key, limit, layer);
        }
        let key = if self.active.is_some() {
            key
        } else {
            *self.aliases.get(&key).unwrap_or(&key)
        };
        let mut error = None;
        for i in 0..self.stores.len() {
            if self.active.is_some_and(|active| active != i) {
                continue;
            }
            if let Ok(index) = self.stores[i].index.binary_search_by_key(&key, |t| t.hash) {
                // Bound the decoded-page cache across all open stores.
                if let Some(old) = self.last_store.replace(i)
                    && old != i
                {
                    self.stores[old].last = None
                }
                match self.stores[i].read(index, limit, layer) {
                    Ok(image) => return Ok(image),
                    Err(e) => error = Some(e),
                }
            }
        }
        if let Some(e) = error {
            return Err(e).with_context(|| format!("Cannot decode {key:016x}"));
        }
        bail!("Texture {key:016x} was not found")
    }

    pub fn palette(&mut self) -> Option<Vec<[u8; 3]>> {
        if self.palette.is_none() {
            const KEY: u64 = 0xfbc2b8d31c2f4684;
            if self.active.is_some() || self.dictionary.is_some() {
                return None;
            }
            let first = self.read(KEY, 4096, 0).ok()?;
            if first.width < 65
                || first.height != 256
                || first.layers > 256
                || first.width != first.original_width
            {
                return None;
            }
            let mut rows = Vec::new();
            let mut add = |image: &ImageData| {
                for row in image.rgba.chunks_exact(image.width as usize * 4) {
                    rows.push(row[256..259].try_into().unwrap());
                }
            };
            add(&first);
            for z in 1..first.layers {
                let page = self.read(KEY, 4096, z).ok()?;
                if page.width != first.width || page.height != first.height {
                    return None;
                }
                add(&page);
            }
            self.palette = Some(rows);
        }
        self.palette.clone()
    }
}
