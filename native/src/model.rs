//! Primary drawable and vehicle preview, ported from the Explorer Python
//! reference and Blender Tools VI geometry/vehicle readers (GPL-3.0-or-later).
use crate::types::{Mesh, Model, Resource, Texture, Vertex};
use anyhow::{Context, Result, bail, ensure};
use glam::Vec3;
use std::collections::{BTreeMap, BTreeSet};

mod geometry;
#[cfg(test)]
mod tests;
mod vehicle;

pub trait ModelContext {
    /// Nested archive stem excludes the .rpf suffix.
    fn read(&mut self, archive: &str, nested: &str, key: u64, kind: &str) -> Result<Resource>;
    /// One RGB sample per row, page-major, from column 64 of the vehicle palette.
    fn palette(&mut self) -> Option<Vec<[u8; 3]>>;
    fn name(&self, key: u64) -> Option<String>;
}

const DIFFUSE: u32 = 0xc8e8c282;
const LAYER_DIFFUSE: u32 = 0x346394ea;
const LAYER: u32 = 0x2bb2ede8;
const MASKS: [u32; 3] = [0xbd71bdbf, 0xfc34f08b, 0x469ebe36];
const GLASS: [u32; 6] = [
    0xfa9cc069, 0x886e660c, 0x4917c9a9, 0x389206d1, 0x31212453, 0xc53bc240,
];

fn role(param: u32) -> String {
    match param {
        DIFFUSE => "Diffuse",
        LAYER_DIFFUSE => "Layer 0 diffuse",
        LAYER => "Layer 0 surface",
        0x1e77bf4c => "Bump",
        0x641631d7 => "Normal",
        0x84c69350 => "Layer 0 normal",
        0xc6f46e79 => "Specular",
        0x2c8d7182 => "Tint palette",
        0x7d4f12e2 => "Layer 1 diffuse",
        0x58b6e707 => "Layer 1 normal",
        0x8e0d63ee => "Emissive",
        _ => return format!("0x{param:08X}"),
    }
    .into()
}

#[derive(Default)]
struct Shader {
    effect: u32,
    maps: BTreeMap<u32, u64>,
}
type Links = BTreeMap<u64, BTreeSet<String>>;
fn links(out: &mut Links, shader: &Shader, prefix: &str) -> Result<()> {
    for (&param, &key) in &shader.maps {
        let roles = out.entry(key).or_default();
        roles.insert(format!("{prefix}{}", role(param)));
        ensure!(
            roles.len() <= 256 && out.len() <= 16_384,
            "Too many texture links"
        );
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct Reader<'a> {
    data: &'a [u8],
    end: usize,
}
impl<'a> Reader<'a> {
    fn new(r: &'a Resource) -> Result<Self> {
        ensure!(
            r.virtual_size > 0
                && r.virtual_size <= r.bytes.len()
                && r.virtual_size <= 64 << 20
                && r.bytes.len() <= 512 << 20,
            "Invalid resource pages"
        );
        Ok(Self {
            data: &r.bytes,
            end: r.virtual_size,
        })
    }
    fn bytes<const N: usize>(&self, p: usize) -> Result<[u8; N]> {
        let b = self
            .data
            .get(p..)
            .and_then(|v| v.first_chunk::<N>())
            .context("Truncated resource")?;
        ensure!(p >= self.end || p + N <= self.end, "Cross-page read");
        Ok(*b)
    }
    fn byte(&self, p: usize) -> Result<u8> {
        self.data.get(p).copied().context("Truncated byte")
    }
    fn short(&self, p: usize) -> Result<usize> {
        Ok(u16::from_le_bytes(self.bytes(p)?) as usize)
    }
    fn word(&self, p: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(p)?))
    }
    fn long(&self, p: usize) -> Result<u64> {
        Ok(u64::from_le_bytes(self.bytes(p)?))
    }
    fn float(&self, p: usize) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(p)?))
    }
    fn vec3(&self, p: usize) -> Result<Vec3> {
        Ok(Vec3::new(
            self.float(p)?,
            self.float(p + 4)?,
            self.float(p + 8)?,
        ))
    }
    fn ptr(&self, p: usize) -> Result<usize> {
        ensure!(p + 8 <= self.end, "Invalid virtual field");
        let off = self.long(p)?.wrapping_sub(0x50000000);
        ensure!(off < self.end as u64, "Invalid virtual pointer");
        Ok(off as usize)
    }
    fn physical(&self, p: usize) -> Result<usize> {
        ensure!(p + 8 <= self.end, "Invalid physical field");
        let off = self.long(p)?.wrapping_sub(0x60000000);
        ensure!(
            off < (self.data.len() - self.end) as u64,
            "Invalid physical pointer"
        );
        Ok(self.end + off as usize)
    }
    fn list(&self, p: usize, n: usize) -> Result<Vec<usize>> {
        let start = self.ptr(p)?;
        ensure!(
            (1..=4096).contains(&n) && start + n * 8 <= self.end,
            "Invalid pointer count"
        );
        (0..n).map(|i| self.ptr(start + i * 8)).collect()
    }
    fn drawables(self) -> impl Iterator<Item = usize> + 'a {
        (0..self.end.saturating_sub(96))
            .step_by(16)
            .filter(move |&off| {
                self.data[off + 83] == 0x50
                    && self.long(off).ok() == Some(0)
                    && matches!(self.long(off + 16).map(|x| x >> 24), Ok(0 | 0x50))
                    && self.check_drawable(off).is_ok()
            })
    }
    fn check_drawable(&self, off: usize) -> Result<()> {
        let lst = self.ptr(off + 80)?;
        let first = self.list(lst, self.short(lst + 8)?)?[0];
        let g = self.ptr(self.ptr(first + 8)?)?;
        self.physical(self.ptr(g + 8)? + 24)?;
        self.physical(self.ptr(self.ptr(g + 64)?)? + 24)?;
        Ok(())
    }
    fn shaders(&self, off: usize) -> Result<Vec<Shader>> {
        if self.long(off + 16)? == 0 {
            return Ok(vec![]);
        }
        let group = self.ptr(off + 16)?;
        let mut result = vec![];
        let mut bindings = 0;
        for shader in self.list(group + 16, self.short(group + 24)?)? {
            let mut maps = BTreeMap::new();
            if self.long(shader + 16)? != 0 && self.long(shader + 32)? != 0 {
                let tex = self.ptr(shader + 16)?;
                let params = self.ptr(shader + 32)?;
                let n = self.byte(params + 1)? as usize;
                bindings += n;
                ensure!(
                    bindings <= 65536 && params + 8 + 8 * n <= self.end,
                    "Invalid material table"
                );
                for i in 0..n {
                    let p = params + 8 + 8 * i;
                    let at = tex + 8 * (self.word(p + 4)? as usize / 4);
                    if at + 8 > self.end || self.long(at)? == 0 {
                        continue;
                    }
                    let r = self.ptr(at)?;
                    if self.long(r + 48)? != 0 {
                        let key = self.long(self.ptr(r + 48)? + 8)?;
                        if key != 0 && key != 0x5d7a3a87cc19967d {
                            maps.insert(self.word(p)?, key);
                        }
                    }
                }
            }
            result.push(Shader {
                effect: self.word(shader)?,
                maps,
            });
        }
        Ok(result)
    }
    fn parts(&self, off: usize, mut visit: impl FnMut(usize, usize) -> Result<()>) -> Result<()> {
        let lst = self.ptr(off + 80)?;
        let mut count = 0;
        for m in self.list(lst, self.short(lst + 8)?)? {
            let shaders = if self.long(m + 32)? != 0 {
                Some(self.ptr(m + 32)?)
            } else {
                None
            };
            let n = self.short(m + 54)?;
            count += n;
            ensure!(count <= 8192, "Too many geometries");
            for (i, g) in self.list(m + 8, n)?.into_iter().enumerate() {
                let slot = if let Some(at) = shaders {
                    self.short(at + 2 * i)?
                } else {
                    0
                };
                visit(slot, g)?;
            }
        }
        Ok(())
    }
}

#[derive(Default, Clone)]
struct Budget {
    vertices: usize,
    triangles: usize,
    parts: usize,
}
impl Budget {
    fn add(&mut self, vertices: usize, triangles: usize, copies: usize) -> Result<()> {
        self.vertices += vertices * copies;
        self.triangles += triangles * copies;
        self.parts += copies;
        self.check()
    }

    fn check(&self) -> Result<()> {
        ensure!(
            self.vertices <= 4_000_000 && self.triangles <= 6_000_000 && self.parts <= 8192,
            "Model exceeds preview budget"
        );
        Ok(())
    }
}

pub fn decode(resource: &Resource, name: &str, ctx: &mut impl ModelContext) -> Result<Model> {
    let reader = Reader::new(resource)?;
    ensure!(reader.end < reader.data.len(), "Missing physical page");
    let mut model = Model::default();
    let mut refs = Links::new();
    let mut budget = Budget::default();
    let recipe = vehicle::recipe(reader, name, ctx).unwrap_or_else(|_| {
        model.warnings.push("Vehicle metadata unavailable".into());
        None
    });
    let paint = recipe.as_ref().and_then(|car| car.paint.as_deref());
    let mut mount = None;
    for (ordinal, off) in reader.drawables().enumerate() {
        ensure!(ordinal < 4096, "Too many drawables");
        let shaders = reader.shaders(off).unwrap_or_else(|_| {
            model.warnings.push(format!(
                "Drawable {} has unsupported materials",
                ordinal + 1
            ));
            vec![]
        });
        for shader in &shaders {
            links(&mut refs, shader, "")?;
        }
        let fallback = Shader::default();
        let result = reader.parts(off, |index, g| {
            let mat = shaders.get(index).unwrap_or(&fallback);
            if !MASKS.contains(&mat.effect) {
                model
                    .meshes
                    .push(reader.mesh(g, mat, paint, &mut budget, 1)?);
                mount.get_or_insert(off);
            }
            Ok(())
        });
        if let Err(e) = result {
            // A damaged drawable may be skipped, but a budget violation is fatal.
            budget.check()?;
            model
                .warnings
                .push(format!("Drawable {} incomplete ({e})", ordinal + 1));
        }
    }
    let Some(off) = mount else {
        bail!(
            "{}",
            model
                .warnings
                .first()
                .map_or("No supported geometry", String::as_str)
        )
    };
    if let Some(car) = recipe
        && !car.wheels.is_empty()
        && car
            .fit(ctx, reader, off, &mut model, &mut refs, &mut budget)
            .is_err()
    {
        model.warnings.push("Wheel locations unavailable".into());
    }
    model.textures = refs
        .into_iter()
        .map(|(key, roles)| Texture {
            key,
            name: ctx.name(key).unwrap_or_default(),
            roles: roles.into_iter().collect(),
        })
        .collect();
    Ok(model)
}
