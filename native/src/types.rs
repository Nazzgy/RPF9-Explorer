//! File identity always travels separately from the visible name.
use std::{collections::HashSet, path::PathBuf};

#[derive(Debug, Clone, Default)]
pub struct Resource {
    pub bytes: Vec<u8>,
    pub virtual_size: usize,
}
#[repr(C)]
#[derive(Debug, Default, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
}
#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub diffuse: Option<u64>,
    pub glass: bool,
}
#[derive(Debug, Clone, Default)]
pub struct Texture {
    pub key: u64,
    pub name: String,
    pub roles: Vec<String>,
}
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub meshes: Vec<Mesh>,
    pub textures: Vec<Texture>,
    pub warnings: Vec<String>,
}
#[derive(Debug, Clone, Default)]
pub struct ImageData {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub original_width: u32,
    pub original_height: u32,
    pub layers: u32,
    pub format: String,
    pub source: String,
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum Kind {
    Folder,
    Stores,
    Archive {
        path: PathBuf,
        base: u64,
        key: Option<u64>,
    },
    Store(PathBuf),
    File {
        path: PathBuf,
        base: u64,
        span: u64,
        index: usize,
        key: u64,
        ext: String,
    },
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
}
pub type Location = Vec<Item>;

#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub enum Sort {
    #[default]
    Name,
    Type,
    Size,
}

impl Item {
    pub fn stores() -> Self {
        Self {
            name: "Texture stores".into(),
            kind: Kind::Stores,
            size: 0,
        }
    }
    pub fn folder(name: &str) -> Self {
        Self {
            name: name.into(),
            kind: Kind::Folder,
            size: 0,
        }
    }
    pub fn leaf(&self) -> &str {
        self.name.rsplit('/').next().unwrap_or(&self.name)
    }
    pub fn key(&self) -> Option<u64> {
        match self.kind {
            Kind::Archive { key, .. } => key,
            Kind::File { key, .. } => Some(key),
            _ => None,
        }
    }
    pub fn container(&self) -> bool {
        matches!(
            self.kind,
            Kind::Folder | Kind::Stores | Kind::Archive { .. }
        )
    }
    pub fn ext(&self) -> &str {
        match &self.kind {
            Kind::Archive { .. } => "rpf",
            Kind::Store(_) => "ttpf",
            Kind::File { ext, .. } => ext,
            _ => "",
        }
    }
    pub fn model(&self) -> bool {
        matches!(self.ext(), "zft" | "zdr" | "zdd")
    }
    pub fn textures(&self) -> bool {
        matches!(self.ext(), "ztd" | "ttpf")
    }
    fn type_parts(&self) -> (&'static str, String) {
        if self.kind == Kind::Folder {
            return ("Folder", String::new());
        }
        let (stem, suffix) = self.leaf().rsplit_once('.').unwrap_or(("", ""));
        let ext = if self.ext().is_empty() {
            suffix
        } else {
            self.ext()
        }
        .to_lowercase();
        let config = || {
            let s = stem.to_lowercase();
            matches!(
                s.as_str(),
                "handlinginfo" | "vehiclehandling" | "vehicleinfo" | "assetlods"
            ) || ["config", "settings", "tunables", "tuneables"]
                .iter()
                .any(|w| s.contains(w))
        };
        let category = match ext.as_str() {
            "rpf" => "Archive",
            "zft" | "zdr" | "zdd" => "Model",
            "ztd" | "ttpf" => "Textures",
            "ini" | "cfg" | "conf" | "config" | "toml" => "Config",
            "zmt" | "meta" | "xml" | "json" | "dat" if config() => "Config",
            "zmt" | "meta" | "ztdup" => "Metadata",
            "zbdr" | "zbdd" | "zbft" => "Ray tracing",
            "dat" | "zdatb" | "xml" | "json" => "Data",
            "zbn" => "Collision",
            "zvert" => "Vertices",
            "txt" => "Text",
            "list" => "List",
            "bk2" => "Video",
            "awc" => "Audio",
            "fxdb" => "Shaders",
            "d3d12pipelinecache" => "Shader cache",
            _ => "Other",
        };
        (category, ext)
    }
    pub fn type_label(&self) -> String {
        let (category, ext) = self.type_parts();
        if ext.is_empty() {
            category.to_owned()
        } else {
            format!(".{ext} - {category}")
        }
    }
}

#[derive(Default, Debug)]
pub struct Listing {
    pub location: Location,
    pub files: Vec<Item>,
    pub items: Vec<Item>,
}
impl Listing {
    pub fn new(location: Location, files: Vec<Item>) -> Self {
        let mut path = location
            .iter()
            .rev()
            .take_while(|i| i.kind == Kind::Folder)
            .map(|i| i.name.as_str())
            .collect::<Vec<_>>();
        path.reverse();
        let mut prefix = path.join("/");
        if !prefix.is_empty() {
            prefix.push('/')
        }
        let mut items = Vec::new();
        let mut dirs = HashSet::new();
        let files = files
            .into_iter()
            .filter_map(|mut row| {
                if !row.name.starts_with(&prefix) {
                    return None;
                }
                if !prefix.is_empty() {
                    row.name.drain(..prefix.len());
                }
                if let Some((folder, _)) = row.name.split_once('/') {
                    if dirs.insert(folder.to_owned()) {
                        items.push(Item::folder(folder))
                    }
                } else {
                    items.push(row.clone())
                }
                Some(row)
            })
            .collect();
        Self {
            location,
            files,
            items,
        }
    }
    pub fn rows(&self, query: &str, sort: Sort, desc: bool) -> Vec<Item> {
        let q = query.trim().to_lowercase();
        let mut rows = if q.is_empty() {
            self.items.clone()
        } else {
            self.files
                .iter()
                .filter(|r| {
                    r.name.to_lowercase().contains(&q)
                        || r.key().is_some_and(|k| format!("{k:016x}").contains(&q))
                })
                .cloned()
                .collect()
        };
        rows.sort_by_cached_key(|r| {
            (
                if sort == Sort::Type {
                    Some(r.type_parts())
                } else {
                    None
                },
                if sort == Sort::Size { r.size } else { 0 },
                r.name.to_lowercase(),
            )
        });
        if desc {
            rows.reverse()
        }
        rows.sort_by_key(|r| r.kind != Kind::Folder);
        rows
    }
}
