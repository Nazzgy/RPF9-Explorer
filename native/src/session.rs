use crate::{
    catalog::Catalog,
    images::Images,
    model::{self, ModelContext},
    names::Names,
    types::*,
};
use anyhow::{Result, bail};
use std::{path::Path, sync::Arc};
use vicerpf_core::hash::name64;

pub struct Session {
    pub catalog: Catalog,
    pub images: Images,
}

pub enum Preview {
    Model(Arc<Model>),
    Textures(Vec<Texture>),
}

impl Session {
    pub fn open(root: &Path, source: &Path, names: Arc<Names>) -> Result<Self> {
        let mut catalog = Catalog::open(root, source, names)?;
        let aliases = catalog
            .related(
                "textures.rpf",
                "",
                name64("ttdb/globalduplicates.ztdup"),
                "",
            )
            .ok();
        let images = Images::new(
            catalog.stores.clone(),
            aliases.as_ref().map(|r| r.bytes.as_slice()),
        );
        Ok(Self { catalog, images })
    }
    pub fn preview(&mut self, item: &Item) -> Result<Preview> {
        self.images.clear();
        if let Kind::Store(path) = &item.kind {
            return Ok(Preview::Textures(self.images.store(path)?));
        }
        if !item.model() && item.ext() != "ztd" {
            bail!("No visual preview for this file type.")
        }
        let res = self.catalog.read(item)?;
        if item.ext() == "ztd" {
            return Ok(Preview::Textures(self.images.dictionary(res)?));
        }
        let model = model::decode(&res, item.leaf(), self)?;
        Ok(Preview::Model(Arc::new(model)))
    }
}

impl ModelContext for Session {
    fn read(&mut self, archive: &str, nested: &str, key: u64, kind: &str) -> Result<Resource> {
        self.catalog.related(archive, nested, key, kind)
    }
    fn name(&self, key: u64) -> Option<String> {
        self.catalog.names.get(key).map(str::to_owned)
    }
    fn palette(&mut self) -> Option<Vec<[u8; 3]>> {
        self.images.palette()
    }
}
