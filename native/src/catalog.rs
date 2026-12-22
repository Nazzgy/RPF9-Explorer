//! Read-only mounts. Paths used to locate archive bytes never come from display labels.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use vicerpf_core::{
    exe::Exe,
    hash::name64,
    rpf::{Archive, Entry},
};
use walkdir::WalkDir;

use crate::names::Names;
use crate::types::{Item, Kind, Listing, Location, Resource};

#[cfg(test)]
mod tests;

const MAX_RESOURCE: u64 = 512 << 20;
const METADATA: &str = "packs/base/data/vehicles/vehicle_metadata";
const FORMATS: [&str; 19] = [
    "rpf", "zmf", "zdr", "zft", "zdd", "ztd", "zbn", "zbd", "zpd", "zbs", "zsd", "zmt", "zsc",
    "zcs", "zdatb", "zbdr", "zbdd", "zbft", "zvert",
];

fn extension(ty: Option<u8>) -> String {
    match ty {
        None => String::new(),
        Some(id) => FORMATS
            .get(id as usize)
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("type{id}")),
    }
}

fn label(stem: Option<&str>, e: &Entry) -> String {
    let mut name = stem
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{:016x}", e.name));
    if e.ty.is_some() {
        name.push('.');
        name.push_str(&extension(e.ty));
    }
    name
}

fn game_file(root: &Path) -> Option<PathBuf> {
    let mut executables = fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|file| {
            let name = file.file_name().to_string_lossy().to_ascii_lowercase();
            (name.starts_with("game_")
                && name.ends_with("_master.exe")
                && file.file_type().is_ok_and(|t| t.is_file()))
            .then(|| file.path())
        })
        .collect::<Vec<_>>();
    executables.sort();
    executables.into_iter().next()
}

pub fn find_game(source: &Path, hint: Option<&Path>) -> Option<PathBuf> {
    let source = std::path::absolute(source).ok()?;
    if source.is_dir() {
        return game_file(&source).map(|_| source);
    }
    source
        .ancestors()
        .skip(1)
        .chain(hint)
        .find(|p| game_file(p).is_some())
        .map(Path::to_owned)
}

fn relative_name(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn archive_header(path: &Path, base: u64) -> Result<[u8; 64]> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(base))?;
    let mut header = [0; 64];
    file.read_exact(&mut header)
        .context("Truncated RPF9 header")?;
    ensure!(
        &header[..4] == b"9FPR",
        "Not an RPF9 archive: {}",
        path.display()
    );
    Ok(header)
}

fn top_level(path: &Path, name: String) -> Result<Item> {
    archive_header(path, 0)?;
    Ok(Item {
        name,
        kind: Kind::Archive {
            path: path.to_owned(),
            base: 0,
            key: None,
        },
        size: path.metadata()?.len(),
    })
}

fn discover(root: &Path, single: Option<&Path>) -> Result<(Vec<Item>, Vec<PathBuf>)> {
    let mut archives = Vec::new();
    let mut stores = Vec::new();
    if let Some(path) = single {
        archives.push(top_level(
            path,
            path.file_name()
                .context("Missing archive name")?
                .to_string_lossy()
                .into_owned(),
        )?);
    }
    for file in WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        if !file.file_type().is_file() {
            continue;
        }
        let path = file.path();
        let Some(ext) = path.extension() else {
            continue;
        };
        if single.is_none() && ext.eq_ignore_ascii_case("rpf") {
            if let Ok(item) = top_level(path, relative_name(root, path)) {
                archives.push(item);
            }
        } else if ext.eq_ignore_ascii_case("ttpf") {
            let name = relative_name(root, path).to_ascii_lowercase();
            if name.starts_with("data/ttdb/")
                || name
                    .strip_prefix("pack/")
                    .and_then(|s| s.split_once('/'))
                    .is_some_and(|(_, p)| p.starts_with("data/ttdb/"))
            {
                stores.push(path.to_owned());
            }
        }
    }
    ensure!(
        !archives.is_empty(),
        "No RPF9 archives found in this folder"
    );
    archives.sort_by(|a, b| a.name.cmp(&b.name));
    stores.sort();
    stores.sort_by_key(|p| {
        !p.file_name()
            .is_some_and(|name| name.to_string_lossy().contains("vehicle"))
    });
    Ok((archives, stores))
}

fn entry_kind(path: &Path, base: u64, span: u64, index: usize, e: &Entry) -> Result<Kind> {
    ensure!(
        e.offset <= span && e.stored <= span - e.offset,
        "Entry exceeds enclosing archive"
    );
    if e.ty == Some(0)
        && e.size >= 64
        && e.size <= e.stored
        && e.chunks.is_empty()
        && e.cipher.is_none()
    {
        Ok(Kind::Archive {
            path: path.to_owned(),
            base: base
                .checked_add(e.offset)
                .context("Invalid nested offset")?,
            key: Some(e.name),
        })
    } else {
        Ok(Kind::File {
            path: path.to_owned(),
            base,
            span,
            index,
            key: e.name,
            ext: extension(e.ty),
        })
    }
}

fn readable(e: &Entry) -> bool {
    e.stored.max(e.size) <= MAX_RESOURCE
        && e.virt <= e.size
        && (e.chunks.is_empty() || e.chunks.iter().map(|c| c.size as u64).sum::<u64>() == e.size)
}

fn payload(exe: &Exe, archive: &Archive, e: &Entry) -> Result<Resource> {
    ensure!(
        readable(e),
        "Invalid resource extent or entry larger than 512 MiB"
    );
    let bytes = archive.read(exe, e)?;
    ensure!(bytes.len() as u64 == e.size, "Incomplete entry");
    Ok(Resource {
        bytes,
        virtual_size: e.virt as usize,
    })
}

pub struct Catalog {
    pub root: PathBuf,
    pub archives: Vec<Item>,
    pub stores: Vec<PathBuf>,
    pub names: Arc<Names>,
    builtins: HashMap<u64, String>,
    exe: Exe,
    cache: VecDeque<Arc<Archive>>,
}

impl Catalog {
    pub fn open(root: &Path, source: &Path, names: Arc<Names>) -> Result<Self> {
        let root = std::path::absolute(root)?;
        let source = std::path::absolute(source)?;
        ensure!(source.exists(), "The selected path does not exist");
        let game =
            game_file(&root).context("Select the game folder containing game_*_master.exe")?;
        let (archives, stores) = discover(&root, source.is_file().then_some(source.as_path()))?;
        let exe = Exe::load(&game).context("Unsupported game installation")?;
        let mut catalog = Self {
            root,
            archives,
            stores,
            names,
            builtins: builtins(),
            exe,
            cache: VecDeque::new(),
        };
        // A detached archive remains usable if optional vehicle metadata is missing.
        if let Ok(data) = catalog.resolve("packs.rpf", METADATA) {
            add_vehicle_names(&catalog.exe, &data, &mut catalog.builtins);
        }
        Ok(catalog)
    }

    fn mount(&mut self, path: &Path, base: u64, span: u64) -> Result<Arc<Archive>> {
        if let Some(p) = self
            .cache
            .iter()
            .find(|p| p.path == path && p.base == base && p.len == span)
        {
            return Ok(Arc::clone(p));
        }
        let length = path.metadata()?.len();
        ensure!(
            span >= 64 && base <= length && span <= length - base,
            "Invalid archive extent"
        );
        let h = archive_header(path, base)?;
        let toc = u32::from_le_bytes(h[4..8].try_into()?) as u64;
        ensure!(
            (64..=span.min(64 << 20)).contains(&toc),
            "Invalid directory extent"
        );
        let a = Arc::new(Archive::open_at(
            &self.exe,
            path,
            base,
            span,
            path.display().to_string(),
        )?);
        ensure!(
            a.entries
                .iter()
                .all(|e| e.offset <= span && e.stored <= span - e.offset),
            "Invalid entry extent"
        );
        if self.cache.len() >= 8 {
            self.cache.pop_front();
        }
        self.cache.push_back(a.clone());
        Ok(a)
    }

    fn resolve(&mut self, archive: &str, nested: &str) -> Result<Arc<Archive>> {
        let file = Path::new(archive);
        ensure!(
            file.file_name() == Some(file.as_os_str()) && archive.ends_with(".rpf"),
            "Invalid related archive name"
        );
        let path = self.root.join(file);
        ensure!(
            path.canonicalize()?.starts_with(self.root.canonicalize()?),
            "Invalid related archive path"
        );
        let top = self.mount(&path, 0, path.metadata()?.len())?;
        if nested.is_empty() {
            return Ok(top);
        }
        let id = name64(nested);
        let (i, e) = top
            .entries
            .iter()
            .enumerate()
            .find(|(_, e)| e.name == id && e.ty == Some(0))
            .context("Missing nested archive")?;
        let Kind::Archive { base, .. } = entry_kind(&path, 0, top.len, i, e)? else {
            bail!("Cannot directly mount this archive")
        };
        self.mount(&path, base, e.size)
    }

    pub fn listing(&mut self, location: &Location) -> Result<Listing> {
        ensure!(location.len() <= 96, "Too many nested folders");
        let parent = location
            .iter()
            .rev()
            .find(|i| !matches!(i.kind, Kind::Folder));
        let files = match parent {
            None => self.archives.clone(),
            Some(Item {
                kind: Kind::Stores, ..
            }) => self
                .stores
                .iter()
                .map(|p| {
                    Ok(Item {
                        name: relative_name(&self.root, p),
                        size: p.metadata()?.len(),
                        kind: Kind::Store(p.clone()),
                    })
                })
                .collect::<Result<Vec<_>>>()?,
            Some(Item {
                kind: Kind::Archive { path, base, .. },
                size,
                ..
            }) => {
                let archive = self.mount(path, *base, *size)?;
                archive
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(index, e)| {
                        let stem = self
                            .builtins
                            .get(&e.name)
                            .map(String::as_str)
                            .or_else(|| self.names.get(e.name));
                        Ok(Item {
                            name: label(stem, e),
                            size: e.size,
                            kind: entry_kind(path, *base, *size, index, e)?,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?
            }
            _ => bail!("Select a folder or archive"),
        };
        Ok(Listing::new(location.clone(), files))
    }

    pub fn read(&mut self, item: &Item) -> Result<Resource> {
        let Kind::File {
            path,
            base,
            span,
            index,
            key,
            ext,
        } = &item.kind
        else {
            bail!("Select an archive entry")
        };
        let archive = self.mount(path, *base, *span)?;
        let e = archive.entries.get(*index).context("Missing entry")?;
        ensure!(
            e.name == *key && extension(e.ty) == *ext && e.size == item.size,
            "Archive selection is stale"
        );
        payload(&self.exe, &archive, e)
    }

    pub fn related(
        &mut self,
        archive: &str,
        nested: &str,
        key: u64,
        kind: &str,
    ) -> Result<Resource> {
        let archive = self.resolve(archive, nested)?;
        let e = archive
            .entries
            .iter()
            .find(|e| e.name == key && extension(e.ty) == kind)
            .with_context(|| format!("Missing related entry {key:016x}"))?;
        payload(&self.exe, &archive, e)
    }
}

fn builtins() -> HashMap<u64, String> {
    let mut names = HashMap::new();
    for name in [
        "levels/americas/vehicles/vehicles_wheels",
        "levels/americas/props/batchslod/am_veh_batchlod",
        METADATA,
        "_common/assetlods",
        "common_vehicle",
        "vehiclecontent",
        "lights_and_vehicleinfo",
        "textures/vehicle_common",
        "ttdb/globalduplicates.ztdup",
    ] {
        names.insert(name64(name), name.to_owned());
    }
    for (prefix, stems) in [
        (
            "cars_",
            "classic compact convertible coupe custom electric hyper luxury muscle off-road pickup sedan sport sport-classic super suv",
        ),
        (
            "",
            "motorbikes trucks boats_small boats_large buses mods_common police vans quads trailers flyers",
        ),
    ] {
        for stem in stems.split_whitespace() {
            let name = format!("levels/americas/vehicles/vehicles_{prefix}{stem}");
            names.insert(name64(&name), name);
        }
    }
    names
}

fn vehicle_candidates(bytes: &[u8], keys: &HashSet<u64>) -> HashSet<String> {
    // Match NUL-terminated ASCII runs, allowing a one-byte prefix in the pool.
    let mut result = HashSet::new();
    for chunk in bytes.split_inclusive(|&v| v == 0) {
        let Some(chunk) = chunk.strip_suffix(&[0]) else {
            continue;
        };
        let start = chunk
            .iter()
            .rposition(|b| !b.is_ascii_alphanumeric() && *b != b'_')
            .map_or(0, |i| i + 1);
        let word = &chunk[start.max(chunk.len().saturating_sub(49))..];
        if word.len() < 2 {
            continue;
        }
        let Ok(word) = std::str::from_utf8(word) else {
            continue;
        };
        for stem in [word, &word[1..]] {
            if stem.len() >= 2 && keys.contains(&name64(&format!("{stem}/vehicleinfo"))) {
                result.insert(stem.to_ascii_lowercase());
                break;
            }
        }
    }
    result
}

fn add_vehicle_names(exe: &Exe, metadata: &Archive, names: &mut HashMap<u64, String>) {
    let content = name64("vehiclecontent");
    let mut keys: HashSet<_> = metadata
        .entries
        .iter()
        .filter(|e| e.ty == Some(11) && e.virt != 0)
        .map(|e| e.name)
        .collect();
    let mut rows: Vec<_> = metadata
        .entries
        .iter()
        .filter(|e| e.ty == Some(11) && (e.virt != 0 || e.name == content) && e.size <= 2 << 20)
        .collect();
    rows.sort_by_key(|e| (e.name != content, e.offset));
    for e in rows {
        if e.name != content && !keys.contains(&e.name) {
            continue;
        }
        let Ok(data) = payload(exe, metadata, e) else {
            continue;
        };
        if e.name != content && !data.bytes.windows(4).any(|s| s == [0x57, 0xa8, 0x9a, 0xe5]) {
            continue;
        }
        for stem in vehicle_candidates(&data.bytes, &keys) {
            let key = name64(&format!("{stem}/vehicleinfo"));
            if e.name != content && key != e.name {
                continue;
            }
            keys.remove(&key);
            for suffix in [
                "",
                "_hi",
                "_mid",
                "_batchlod",
                "/vehicleinfo",
                "/vehicleinfostr",
                "/lights",
                "/handlinginfo",
                "/hullinfo",
            ] {
                let name = format!("{stem}{suffix}");
                names.insert(name64(&name), name);
            }
        }
    }
}
