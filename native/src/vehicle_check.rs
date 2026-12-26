//! Structural inspection of the first single-stem loose vehicle package.
//! No archive discovery, registration, rendering or simulation is performed.
use crate::{
    model::{self, ModelContext},
    types::Resource,
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};
use vicerpf_core::hash::{joaat, name64};

/// Raw material IDs and counts per collision shape or triangle.
#[derive(Debug, Default)]
pub struct CollisionMaterials {
    pub boxes: BTreeMap<u16, usize>,
    pub discs: BTreeMap<u16, usize>,
    /// Face counts by material word, including the upper flag bits.
    pub triangles: BTreeMap<u32, usize>,
    /// Glass primitives whose material word has its high bit clear.
    pub unflagged_windows: Vec<usize>,
}

#[derive(Debug, Default)]
pub struct Report {
    /// Supported preview triangles in High, Mid, Low, Base order.
    pub triangles: [usize; 4],
    /// Three preview levels each for the normal and pickup distant drawables.
    pub batches: [[usize; 3]; 2],
    pub handling_modes: usize,
    /// Keep each fragment separate. Shared collision layouts repeat across LODs.
    pub collision_materials: BTreeMap<String, CollisionMaterials>,
    /// Number of window records per fragment, including zero for an absent map.
    pub shatter_maps: BTreeMap<String, usize>,
    pub diagnostics: Vec<String>,
}

fn read(path: &Path, version: u32) -> Result<Resource> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file(), "Expected a regular loose file");
    let mut file = fs::File::open(path)?;
    let mut header = [0u8; 16];
    file.read_exact(&mut header)?;
    let v = word(&header, 8)?;
    let p = word(&header, 12)?;
    ensure!(
        &header[..4] == b"RSC8"
            && word(&header, 4)? == version
            && 0x1f00 + ((v & 15) << 4) + (p & 15) == version,
        "Invalid RSC8 version or page flags"
    );
    let virtual_size = (v & !15) as usize;
    let physical = (p & !15) as usize;
    ensure!(
        (1..=64 << 20).contains(&virtual_size)
            && physical < 1 << 28
            && (physical == 0) == (version == 0x1f03)
            && meta.len() == 16 + (virtual_size + physical) as u64,
        "Invalid RSC8 page sizes"
    );
    let mut bytes = vec![0; virtual_size + physical];
    file.read_exact(&mut bytes)?;
    Ok(Resource {
        bytes,
        virtual_size,
    })
}

fn span(data: &[u8], at: usize, len: usize) -> Result<&[u8]> {
    data.get(at..)
        .and_then(|b| b.get(..len))
        .context("Truncated resource field")
}
fn short(data: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(span(data, at, 2)?.try_into()?) as usize)
}
fn word(data: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(span(data, at, 4)?.try_into()?))
}
fn long(data: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(span(data, at, 8)?.try_into()?))
}
fn ptr(data: &[u8], at: usize) -> Result<usize> {
    let pos = long(data, at)?.wrapping_sub(0x50000000);
    ensure!(pos < data.len() as u64, "Invalid virtual pointer");
    Ok(pos as usize)
}
fn label(data: &[u8], field: usize) -> Result<&str> {
    let text = &data[ptr(data, field)?..];
    let len = text
        .iter()
        .take(120)
        .position(|x| *x == 0)
        .context("Unterminated label")?;
    ensure!(len > 0, "Empty label");
    Ok(std::str::from_utf8(&text[..len])?)
}

struct Offline;
impl ModelContext for Offline {
    fn read(&mut self, _: &str, _: &str, _: u64, _: &str) -> Result<Resource> {
        bail!("No archive in loose check")
    }
    fn name(&self, _: u64) -> Option<String> {
        None
    }
    fn palette(&mut self) -> Option<Vec<[u8; 3]>> {
        None
    }
}

fn wheels(data: &[u8], draw: usize) -> Result<Vec<(String, usize)>> {
    if long(data, draw + 144)? != 0 {
        let header = ptr(data, draw + 144)?;
        span(data, header, 104)?;
        for offset in [40, 56] {
            let count = word(data, header + offset)? as usize;
            if count == 0 {
                continue;
            }
            let start = ptr(data, header + offset + 8)?;
            ensure!(count <= 4096, "Invalid joint limit count");
            let size = count * 48;
            span(data, start, size)?;
            ensure!(
                start + size <= header || start >= header + 104,
                "Joint limits overlap the joint header"
            );
        }
    }
    let sk = ptr(data, draw + 24)?;
    let n = short(data, sk + 108)?;
    ensure!((1..=4096).contains(&n), "Invalid bone count");
    let base = ptr(data, sk + 40)?;
    // The release path reads this independently from the skeleton count.
    ensure!(
        base >= 16 && long(data, base - 16)? == n as u64,
        "Invalid bone array allocation count"
    );
    ensure!(
        long(data, base - 8)? == 0,
        "Invalid bone array reserved field"
    );
    span(data, base, n * 80)?;
    let mut names = BTreeSet::new();
    let mut bones = Vec::new();
    let mut mapped = 0;
    for i in 0..n {
        let row = base + 80 * i;
        if short(data, row + 66)? & 0x0004 != 0 {
            mapped += 1;
        }
        let key = label(data, row + 48)?;
        let parent = short(data, row + 70)?;
        ensure!(
            names.insert(key)
                && word(data, row + 28)? == joaat(key)
                && short(data, row + 72)? == i
                && if i == 0 {
                    parent == 65535 && key == "chassis"
                } else {
                    parent < i
                },
            "Invalid or duplicate joint {key}"
        );
        bones.push((key.to_owned(), parent));
    }
    ensure!(
        short(data, sk + 118)? == mapped,
        "Invalid mapped bone count"
    );
    Ok(bones)
}

// Other geometry bounds (including open sheets) have different topology.
// Restrict these checks to the writer's eight-vertex closed mesh layout.
fn is_cuboid(data: &[u8], bound: usize) -> Result<bool> {
    Ok(short(data, bound + 16)? == 0x4304
        && word(data, bound + 208)? == 8
        && word(data, bound + 212)? == 12)
}

fn face_materials(data: &[u8], bound: usize) -> Result<[u32; 12]> {
    let count = span(data, bound + 288, 1)?[0] as usize;
    let materials = span(data, ptr(data, bound + 240)?, 8 * count)?;
    let slots = span(data, ptr(data, bound + 280)?, 12)?;
    let mut result = [0; 12];
    for (i, &slot) in slots.iter().enumerate() {
        ensure!(
            (slot as usize) < count,
            "Invalid triangle material slot on face {i}"
        );
        result[i] = word(materials, 8 * slot as usize)?;
    }
    Ok(result)
}

fn cuboid(data: &[u8], bound: usize) -> Result<()> {
    ensure!(word(data, bound + 132)? == 8, "Invalid inner vertex count");
    for offset in [120, 176] {
        span(data, ptr(data, bound + offset)?, 8 * 6)?;
    }
    let counts = span(data, ptr(data, bound + 192)?, 32)?;
    let lists = ptr(data, bound + 200)?;
    span(data, lists, 64)?;
    let mut covered = 0u8;
    for octant in 0..8 {
        let n = word(counts, octant * 4)? as usize;
        ensure!((1..=8).contains(&n), "Invalid octant size");
        let ids = span(data, ptr(data, lists + octant * 8)?, n * 4)?;
        let mut seen = 0u8;
        for i in 0..n {
            let id = word(ids, 4 * i)?;
            ensure!(id < 8 && seen & (1 << id) == 0, "Invalid octant vertex");
            seen |= 1 << id;
        }
        covered |= seen;
    }
    ensure!(covered == 255, "Incomplete octant vertex coverage");

    let faces = span(data, ptr(data, bound + 136)?, 12 * 16)?;
    let mut edges = [[None; 8]; 8];
    let mut last = [usize::MAX; 8];
    for (i, face) in faces.chunks_exact(16).enumerate() {
        ensure!(face[3] == 0, "Invalid polygon type on face {i}");
        for edge in 0..3 {
            let a = short(face, 4 + 2 * edge)?;
            let b = short(face, 4 + 2 * ((edge + 1) % 3))?;
            let other = short(face, 10 + 2 * edge)?;
            ensure!(
                a < 8 && b < 8 && a != b && other < 12 && other != i,
                "Invalid edge on face {i}"
            );
            ensure!(
                edges[a][b].replace((i, other)).is_none(),
                "Duplicate directed edge on face {i}"
            );
            last[a] = i;
        }
    }
    ensure!(!last.contains(&usize::MAX), "Unused cuboid vertex");
    for (a, row) in edges.iter().enumerate() {
        for (b, edge) in row.iter().enumerate() {
            if let Some((i, other)) = *edge {
                ensure!(
                    edges[b][a] == Some((other, i)),
                    "Missing reciprocal edge on face {i}"
                );
            }
        }
    }
    if long(data, bound + 264)? != 0 {
        let aux = ptr(data, bound + 264)?;
        ensure!(
            word(data, aux + 16)? == 8 && word(data, aux + 20)? == 8,
            "Invalid cuboid incidence count"
        );
        let incidence = span(data, ptr(data, aux + 24)?, 16)?;
        for (i, expected) in last.into_iter().enumerate() {
            ensure!(
                short(incidence, 2 * i)? == expected,
                "Wrong last incident triangle for vertex {i}"
            );
        }
    }
    Ok(())
}

fn physics(data: &[u8], bone_count: usize) -> Result<CollisionMaterials> {
    let mut materials = CollisionMaterials::default();
    let ng = short(data, 52)?;
    let nc = short(data, 54)?;
    if ng == 0 && nc == 0 && long(data, 32)? == 0 && long(data, 40)? == 0 {
        return Ok(materials);
    }
    ensure!(ng > 0 && nc >= ng, "Incomplete group or child array");
    let groups = ptr(data, 32)?;
    let children = ptr(data, 40)?;
    // Both arrays own a 64-bit count, but only children have a padded header.
    ensure!(
        groups % 16 == 8 && long(data, groups - 8)? == ng as u64,
        "Invalid group allocation header"
    );
    ensure!(
        children >= 16
            && children % 16 == 0
            && long(data, children - 16)? == nc as u64
            && long(data, children - 8)? == 0,
        "Invalid child allocation header"
    );
    span(data, groups, ng * 112)?;
    span(data, children, nc * 80)?;
    ensure!(
        groups + ng * 112 <= children - 16 || children + nc * 80 <= groups - 8,
        "Group and child allocations overlap"
    );
    // In authored fragments each group owns one consecutive run of children.
    let mut cursor = 0;
    for i in 0..ng {
        let group = groups + 112 * i;
        let start = short(data, group + 26)?;
        let end = short(data, group + 28)?;
        ensure!(
            short(data, group + 16)? < bone_count,
            "Invalid bone in group {i}"
        );
        ensure!(
            start == cursor && start < end && end <= nc,
            "Invalid child range for group {i}"
        );
        for j in start..end {
            let child = children + 80 * j;
            ensure!(
                short(data, child + 72)? == i && short(data, child + 74)? == j,
                "Invalid binding for child {j} in group {i}"
            );
            if long(data, child + 48)? == 0 {
                continue;
            }
            let bound = ptr(data, child + 48)?;
            // Geometry bounds use their own material tables. Only boxes and
            // discs have a verified primitive ID at this offset.
            let counts = match span(data, bound + 16, 1)?[0] {
                3 => &mut materials.boxes,
                8 => &mut materials.discs,
                4 if is_cuboid(data, bound)? => {
                    cuboid(data, bound).with_context(|| format!("Invalid cuboid child {j}"))?;
                    for material in face_materials(data, bound)? {
                        *materials.triangles.entry(material).or_default() += 1;
                    }
                    continue;
                }
                _ => continue,
            };
            let id = short(data, bound + 76)? as u16;
            *counts.entry(id).or_default() += 1;
            if matches!(id, 0x364f | 0x5dcc) && word(data, bound + 76)? & 0x80000000 == 0 {
                materials.unflagged_windows.push(j);
            }
        }
        cursor = end;
    }
    ensure!(cursor == nc, "Unassigned children");
    Ok(materials)
}

// CWGV row offsets start at the end of the u16 directory. Pixel values may
// contain literal FF bytes, so read inclusive lengths before looking for a stop.
fn pane_pixels(pane: &[u8]) -> Result<()> {
    let width = short(pane, 72)?;
    let height = short(pane, 74)?;
    let flags = word(pane, 96)?;
    ensure!((flags >> 16) & 0xfff == 2, "Unsupported CWGV version");
    let payload = span(pane, 112, word(pane, 76)? as usize)?;
    if payload.is_empty() && (width, height) == (1, 1) {
        return Ok(());
    }
    ensure!(
        (1..=255).contains(&width) && height > 0,
        "Invalid CWGV dimensions"
    );
    let rows = payload
        .get(2 * height..)
        .context("Truncated CWGV row directory")?;
    let run = |row: &[u8]| -> Result<(usize, usize, usize)> {
        let first = span(row, 0, 2)?;
        let (lo, hi) = (first[0] as usize, first[1] as usize);
        ensure!(lo <= hi && hi < width, "Invalid CWGV run");
        Ok((lo, hi, 3 + hi - lo))
    };
    ensure!(short(payload, 0)? == 0, "Invalid first CWGV offset");
    for i in 0..height {
        let start = short(payload, 2 * i)?;
        let end = if i + 1 == height {
            rows.len()
        } else {
            short(payload, 2 * i + 2)?
        };
        let row = rows.get(start..end).context("Invalid CWGV row offsets")?;
        if flags & 0x10000000 != 0 && row == [255] {
            continue;
        }
        let (_, hi, next) = run(row)?;
        let tail = row.get(next..).context("Truncated CWGV run")?;
        if tail == [255] {
            continue;
        }
        let (second, _, size) = run(tail)?;
        ensure!(
            second > hi + 1 && tail.len() == size,
            "Invalid second CWGV run"
        );
    }
    Ok(())
}

// The pane stores a geometry ordinal in model 0 of slot 0. Mid and Low
// can have different geometry orders even when sharing the same ZFT.
fn pane_owners(r: &Resource, draw: usize, index: usize, bones: usize) -> Result<BTreeSet<usize>> {
    let data = &r.bytes[..r.virtual_size];
    let list = ptr(data, draw + 80)?;
    ensure!(short(data, list + 8)? > 0, "Missing pane model");
    let model = ptr(data, ptr(data, list)?)?;
    let geometries = short(data, model + 54)?;
    ensure!(
        index < geometries && geometries == short(data, model + 16)?,
        "Invalid pane geometry ordinal"
    );
    let slot = short(data, ptr(data, model + 32)? + 2 * index)?;
    let group = ptr(data, draw + 16)?;
    ensure!(slot < short(data, group + 24)?, "Invalid pane shader index");
    let shader = ptr(data, ptr(data, group + 16)? + 8 * slot)?;
    ensure!(
        word(data, shader)? == joaat("standard_vehicle_glass"),
        "Pane geometry lacks the window shader"
    );
    let mask = span(data, ptr(data, model + 40)? + 144 * index, 144)?;
    let geom = ptr(data, ptr(data, model + 8)? + 8 * index)?;
    let vb = ptr(data, geom + 8)?;
    let decl = ptr(data, vb + 64)?;
    let count = long(data, decl + 312)? >> 10;
    let width = span(data, decl + 228, 1)?[0] as usize;
    ensure!(
        (1..=65535).contains(&count) && matches!(width, 1 | 2),
        "Invalid pane bone channel"
    );
    let start = long(data, vb + 24)?
        .checked_sub(0x60000000)
        .context("Invalid pane vertex pointer")?;
    let physical = &r.bytes[r.virtual_size..];
    let len = word(data, vb + 8)? as usize * (short(data, vb + 12)? & 4095);
    let stream = span(physical, usize::try_from(start)?, len)?;
    let ids = span(
        stream,
        word(data, decl + 80)? as usize,
        width * count as usize,
    )?;
    let mut owners = BTreeSet::new();
    for bytes in ids.chunks_exact(width) {
        let id = if width == 1 {
            bytes[0] as usize
        } else {
            short(bytes, 0)? & 4095
        };
        ensure!(
            id < bones && id < mask.len() * 8 && mask[id / 8] & (1 << (id % 8)) != 0,
            "Invalid pane joint or mask"
        );
        owners.insert(id);
    }
    Ok(owners)
}

fn shatter_maps(r: &Resource, draw: usize, bones: usize) -> Result<BTreeSet<usize>> {
    let data = &r.bytes[..r.virtual_size];
    let mut mapped = BTreeSet::new();
    if long(data, 240)? == 0 {
        return Ok(mapped);
    }
    let base = ptr(data, 240)?;
    let table = span(data, base, word(data, base + 8)? as usize)?;
    ensure!(
        base.is_multiple_of(16) && span(table, 0, 4)? == b"HWGV" && short(table, 4)? == 112,
        "Invalid HWGV header"
    );
    let count = short(table, 6)?;
    let children = short(data, 54)?;
    ensure!(count <= children, "Too many CWGV records");
    span(table, 12, 8 * count)?;
    let mut previous = 12 + 8 * count;
    let mut geometry = BTreeMap::new();
    for i in 0..count {
        let child = word(table, 12 + i * 8)? as usize;
        let offset = word(table, 16 + i * 8)? as usize;
        ensure!(
            child < children && mapped.last().is_none_or(|&prior| prior < child),
            "Unsorted, duplicate or invalid CWGV child"
        );
        mapped.insert(child);
        ensure!(
            offset == previous.next_multiple_of(16)
                && span(table, previous, offset - previous)?
                    .iter()
                    .all(|&b| b == 0),
            "Overlapping or misaligned CWGV record"
        );
        let header = span(table, offset, 112)?;
        ensure!(
            &header[64..68] == b"CWGV" && short(header, 68)? == child,
            "Wrong CWGV identity"
        );
        let size = 112 + word(header, 76)? as usize;
        pane_pixels(span(table, offset, size)?)?;
        previous = offset + size;
        let ordinal = short(header, 70)?;
        let row = ptr(data, 40)? + 80 * child;
        let bound = ptr(data, row + 48).context("Missing CWGV collision bound")?;
        if is_cuboid(data, bound)? {
            let words = face_materials(data, bound)?;
            ensure!(
                matches!(words[0], 0x8400364f | 0x84005dcc)
                    && words.iter().all(|&id| id == words[0]),
                "CWGV child {child} lacks a consistent glass material"
            );
        }
        let group = short(data, row + 72)?;
        let bone = short(data, ptr(data, 32)? + 112 * group + 16)?;
        if let std::collections::btree_map::Entry::Vacant(slot) = geometry.entry(ordinal) {
            slot.insert(pane_owners(r, draw, ordinal, bones)?);
        }
        ensure!(
            geometry[&ordinal].contains(&bone),
            "CWGV child {child} and render geometry disagree on the pane joint"
        );
    }
    if count != 0 {
        ensure!(
            table.len() == previous.next_multiple_of(16)
                && table[previous..].iter().all(|&b| b == 0),
            "Invalid HWGV length or padding"
        );
    }
    Ok(mapped)
}

fn single_body_solver(data: &[u8], grid: usize, nodes: usize, cells: usize) -> Result<()> {
    let field = grid + 240;
    if span(data, field, 16)? == [0; 16] {
        return Ok(());
    }
    // The exported arrays use paired u16 count/capacity fields. Never
    // follow a virtual pointer into the physical page or an earlier array.
    let mut spans = vec![(grid, grid + 256)];
    let mut array = |at, count, stride, name: &str| -> Result<usize> {
        ensure!(
            count > 0 && short(data, at + 8)? == count && short(data, at + 10)? == count,
            "Invalid solver {name} count or capacity"
        );
        let base = ptr(data, at).with_context(|| format!("Invalid solver {name} pointer"))?;
        let size = count * stride;
        span(data, base, size).with_context(|| format!("Truncated solver {name} array"))?;
        ensure!(
            spans
                .iter()
                .all(|&(lo, hi)| base + size <= lo || base >= hi),
            "Overlapping solver {name} array"
        );
        spans.push((base, base + size));
        Ok(base)
    };
    let root = array(field, 1, 360, "root")?;
    let points = array(root, nodes, 16, "point")?;
    let bricks = array(root + 80, cells, 44, "cell")?;
    let hinges = short(data, root + 136)?;
    ensure!(
        data[root + 251] == u8::from(hinges != 0),
        "Invalid solver hinge flag for {hinges} hinges"
    );
    let finite = |at, n, label: &str| -> Result<()> {
        for i in 0..n {
            ensure!(
                f32::from_bits(word(data, at + i * 4)?).is_finite(),
                "Non-finite solver {label} value"
            );
        }
        Ok(())
    };
    finite(root + 280, 1, "mass")?;
    finite(points, 4 * nodes, "point")?;
    for i in 0..cells {
        let at = bricks + 44 * i;
        for j in 0..8 {
            ensure!(
                short(data, at + 2 * j)? < nodes,
                "Invalid solver corner {j} in cell {i}"
            );
        }
        finite(at + 16, 7, "cell")?;
    }
    if hinges == 0 {
        ensure!(
            span(data, root + 128, 16)? == [0; 16],
            "Invalid empty hinge array"
        );
    } else {
        let base = array(root + 128, hinges, 40, "hinge")?;
        for i in 0..hinges {
            let at = base + 40 * i;
            for j in 0..6 {
                ensure!(
                    short(data, at + 2 * j)? < nodes,
                    "Invalid node {j} in solver hinge {i}"
                );
            }
            finite(at + 12, 7, "hinge")?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Fragments {
    skeleton: Option<Vec<(String, usize)>>,
    // High and Mid are inspected before Base. Only Base identifies the grid layout.
    secondary: Vec<Option<u32>>,
}

fn drawable_link(data: &[u8], draw: usize) -> Result<u32> {
    let id = word(data, draw + 256)?;
    ensure!(
        word(data, draw + 200)? == 1
            && id & 0xffff == 1
            && span(data, ptr(data, draw + 232)?, 5)? == b"skel\0",
        "Invalid drawable deformation link"
    );
    Ok(id)
}

#[derive(Clone, Copy)]
struct Region {
    flags: usize,
    bone: usize,
    nodes: usize,
    first_node: usize,
    cells: usize,
    first_cell: usize,
    pair: usize,
}

impl Region {
    fn contains(&self, cell: usize) -> bool {
        (self.first_cell..self.first_cell + self.cells).contains(&cell)
    }
}

fn grid_array(data: &[u8], field: usize, count: usize, stride: usize) -> Result<usize> {
    ensure!(
        short(data, field + 8)? == count && short(data, field + 10)? == count,
        "Invalid grid array count at {field}"
    );
    let start = ptr(data, field)?;
    span(data, start, count * stride)?;
    Ok(start)
}

fn regions(data: &[u8], grid: usize, bones: &[(String, usize)]) -> Result<Vec<Region>> {
    let n = short(data, grid + 56)?;
    let panels = (n - 1) / 2;
    let base = grid_array(data, grid + 48, n, 22)?;
    let nn = short(data, grid + 72)?;
    let nc = short(data, grid + 104)?;
    let xyz = grid_array(data, grid + 64, nn, 12)?;
    let cells = grid_array(data, grid + 96, nc, 32)?;
    let mut list = Vec::with_capacity(n);
    let mut node = 0;
    let mut cell = 0;
    for i in 0..n {
        let at = base + 22 * i;
        let r = Region {
            flags: short(data, at)?,
            nodes: short(data, at + 4)?,
            first_node: short(data, at + 6)?,
            cells: short(data, at + 8)?,
            first_cell: short(data, at + 10)?,
            bone: short(data, at + 12)?,
            pair: short(data, at + 20)?,
        };
        ensure!(
            r.nodes >= 8
                && r.cells > 0
                && r.first_node == node
                && r.first_cell == cell
                && node + r.nodes <= nn
                && cell + r.cells <= nc
                && r.bone < bones.len(),
            "Invalid region {i} range"
        );
        let (flags, dimension, parent, solver, pair) = if i == 0 {
            (7, 3, 65535, 0, 65535)
        } else if i <= panels {
            (40, 2, 0, 65535, i + panels)
        } else {
            (49, 2, 0, 65535, i - panels)
        };
        ensure!(
            r.flags == flags
                && short(data, at + 2)? == dimension
                && short(data, at + 14)? == parent
                && short(data, at + 16)? == solver
                && short(data, at + 18)? == 65535
                && r.pair == pair
                && (i != 0 || r.bone == 0),
            "Wrong descriptor for region {i}"
        );
        for j in cell..cell + r.cells {
            for k in 0..8 {
                let v = short(data, cells + 32 * j + 2 * k)?;
                ensure!(
                    (node..node + r.nodes).contains(&v),
                    "Corner outside region {i} in cell {j}"
                );
            }
        }
        node += r.nodes;
        cell += r.cells;
        list.push(r);
    }
    ensure!(node == nn && cell == nc, "Unassigned nodes or cells");
    if panels == 0 {
        return Ok(list);
    }
    let root = list[0];
    let anchors = grid_array(data, grid + 112, nn - root.nodes, 8)?;
    let samples = grid_array(data, grid + 80, nc, 2)?;
    grid_array(data, grid + 224, root.cells, 112)?;
    grid_array(data, grid + 296, n, 120)?;
    for i in 0..nc {
        ensure!(
            short(data, samples + 2 * i)? == if i < root.cells { i } else { 65535 },
            "Invalid collision field for cell {i}"
        );
    }
    let markers = ptr(data, grid + 32)?;
    for (i, panel) in list.iter().enumerate().take(1 + panels).skip(1) {
        let mirror = list[panel.pair];
        ensure!(
            panel.bone == mirror.bone && panel.nodes == mirror.nodes && panel.cells == mirror.cells,
            "Unequal paired panel regions"
        );
        let (name, parent) = &bones[panel.bone];
        let pivot = markers + 48 * panel.bone;
        ensure!(
            matches!(name.as_str(), "bonnet" | "boot")
                && *parent == 0
                && short(data, pivot)? == 1031
                && short(data, pivot + 4)? == 0
                && short(data, pivot + 6)? == i
                && root.contains(short(data, pivot + 8)?),
            "Invalid panel pivot {name}"
        );
        let mesh_name = format!("{name}_mesh");
        if let Some(mesh) = bones.iter().position(|(key, _)| key == &mesh_name) {
            let marker = markers + 48 * mesh;
            ensure!(
                bones[mesh].1 == panel.bone
                    && short(data, marker)? == 3
                    && short(data, marker + 4)? == panel.pair
                    && short(data, marker + 6)? == 65535
                    && mirror.contains(short(data, marker + 8)?),
                "Invalid child marker for {name}"
            );
        }
        for (start, stride, origin) in [(xyz, 12, 0), (anchors, 8, root.nodes)] {
            let at = |row: Region| start + (row.first_node - origin) * stride;
            ensure!(
                span(data, at(*panel), stride * panel.nodes)?
                    == span(data, at(mirror), stride * panel.nodes)?,
                "Paired positions or anchors differ for {name}"
            );
        }
        for j in 0..panel.nodes {
            let offset = anchors + 8 * (panel.first_node - root.nodes + j);
            ensure!(
                root.contains(short(data, offset)?),
                "Panel anchor outside root cells"
            );
        }
        for j in 0..panel.cells {
            for k in 0..8 {
                let corner = |r: Region| short(data, cells + 32 * (r.first_cell + j) + 2 * k);
                ensure!(
                    corner(*panel)? - panel.first_node == corner(mirror)? - mirror.first_node,
                    "Paired corners differ for {name}"
                );
            }
        }
    }
    Ok(list)
}

fn render_map(
    data: &[u8],
    grid: usize,
    draw: usize,
    secondary: &[Option<u32>],
    bodies: &[Region],
) -> Result<()> {
    let map = ptr(data, 232).context("Missing Base render map")?;
    let header = span(data, map, 208)?;
    ensure!(word(data, map)? == 1001, "Invalid render map version");
    ensure!(
        header[64..].iter().all(|&b| b == 0),
        "Unexpected render map tail"
    );
    let id = drawable_link(data, draw)?;
    ensure!(
        short(data, map + 4)? == short(data, grid + 20)?
            && short(data, map + 6)? == (id >> 16) as usize,
        "Mismatched grid and drawable identifiers"
    );
    ensure!(
        secondary == [Some(id), Some(id)],
        "High and Mid must reference the Base render map without owning a copy"
    );
    let joints = short(data, grid + 40)?;
    let nodes = short(data, grid + 72)?;
    let cells = short(data, grid + 104)?;
    let mut spans = vec![(map, map + 208)];
    let mut table = |offset, count, stride| -> Result<usize> {
        let field = map + offset;
        ensure!(
            short(data, field + 8)? == count && short(data, field + 10)? == count,
            "Invalid render map table count at +{offset}"
        );
        let pos = ptr(data, field)?;
        let size = count * stride;
        span(data, pos, size)?;
        ensure!(
            spans.iter().all(|&(lo, hi)| pos + size <= lo || pos >= hi),
            "Overlapping render map table at +{offset}"
        );
        spans.push((pos, pos + size));
        Ok(pos)
    };
    let packed = table(16, 2 + nodes + cells, 16)?;
    let joint_map = table(32, joints, 8)?;
    let region = table(48, bodies.len(), 8)?;
    for (i, expected) in [
        joints,
        bodies.len(),
        nodes,
        cells,
        2,
        2 + nodes,
        0xffff_ffff,
        0xffff_ffff,
    ]
    .into_iter()
    .enumerate()
    {
        ensure!(
            word(data, packed + i * 4)? as usize == expected,
            "Wrong packed header word {i}"
        );
    }
    let positions = ptr(data, grid + 64)?;
    let topology = ptr(data, grid + 96)?;
    for i in 0..nodes {
        let xyz = span(data, positions + 12 * i, 12)?;
        let row = span(data, packed + 32 + 16 * i, 16)?;
        ensure!(
            row[..12] == *xyz
                && row[12..] == xyz[..4]
                && xyz
                    .chunks_exact(4)
                    .all(|b| f32::from_le_bytes(b.try_into().unwrap()).is_finite()),
            "Wrong XYZX at node {i}"
        );
    }
    for i in 0..cells {
        ensure!(
            span(data, packed + 32 + 16 * (nodes + i), 16)? == span(data, topology + 32 * i, 16)?,
            "Wrong packed corners in cell {i}"
        );
    }
    let markers = ptr(data, grid + 32)?;
    for i in 0..joints {
        let marker = markers + 48 * i;
        let row = joint_map + 8 * i;
        let rigid = short(data, marker)? & 0x200 != 0;
        let root = short(data, marker + 6)?;
        let owner = short(data, marker + 4)?;
        let cell = short(data, marker + 8)?;
        if cell != 65535 {
            ensure!(
                bodies
                    .get(owner)
                    .is_some_and(|region| region.contains(cell)),
                "Wrong marker cell owner for joint {i}"
            );
        }
        let expected = bodies.iter().position(|r| r.bone == i).unwrap_or(65535);
        ensure!(root == expected, "Wrong region root for joint {i}");
        let (body, first) = if rigid {
            (65535, 65535)
        } else {
            let mut j = if root == 65535 { owner } else { root };
            let r = bodies.get(j).context("Invalid render body")?;
            if r.flags & 8 != 0 {
                j = r.pair;
            }
            (j, bodies.get(j).context("Invalid render pair")?.first_cell)
        };
        ensure!(
            short(data, row)? == body
                && short(data, row + 2)? == first
                && short(data, row + 4)? == root
                && short(data, row + 6)? == short(data, marker + 2)?,
            "Wrong render binding for joint {i}"
        );
    }
    for (i, r) in bodies.iter().enumerate() {
        let row = region + 8 * i;
        ensure!(
            short(data, row)? == (r.flags >> 3) & 1
                && short(data, row + 2)? == r.pair
                && short(data, row + 4)? == r.cells
                && short(data, row + 6)? == r.first_cell,
            "Wrong render region {i}"
        );
    }
    Ok(())
}

fn deformation(
    data: &[u8],
    bones: &[(String, usize)],
    draw: usize,
    secondary: &[Option<u32>],
) -> Result<()> {
    if long(data, 160)? == 0 {
        return Ok(());
    }
    let grid = ptr(data, 160)?;
    if word(data, grid)? != 675 {
        return Ok(());
    }
    let count = short(data, grid + 56)?;
    let declared = word(data, grid + 8)? as usize;
    // Stock multi-body solvers can carry different hinge and ownership rules.
    // Only opt into the authored 40/49 panel layout when its signature matches.
    if count != 1 {
        let candidate = if matches!(count, 3 | 5) {
            count
        } else {
            declared
        };
        if !matches!(candidate, 3 | 5) {
            return Ok(());
        }
        let panels = (candidate - 1) / 2;
        let signature = declared == count
            && word(data, grid + 12)? as usize == panels + 1
            && word(data, grid + 16)? as usize == panels;
        let Some(p) = ptr(data, grid + 48).ok() else {
            ensure!(
                !signature || short(data, grid + 248)? != 1,
                "Missing panel regions"
            );
            return Ok(());
        };
        let primary = short(data, p + 22).ok() == Some(40);
        let mirror = short(data, p + 22 * (1 + panels)).ok() == Some(49);
        if !(primary && mirror || (primary || mirror) && signature && short(data, grid + 248)? == 1)
        {
            return Ok(());
        }
        ensure!(
            signature
                && word(data, grid + 4)? as usize == bones.len()
                && short(data, grid + 248)? == 1,
            "Invalid passive panel counts"
        );
    }
    ensure!(
        short(data, grid + 40)? == bones.len() && short(data, grid + 42)? == bones.len(),
        "Deformation marker count differs from skeleton"
    );
    let markers = ptr(data, grid + 32)?;
    span(data, markers, 48 * bones.len())?;
    let cells = short(data, grid + 104)?;
    ensure!(cells > 0, "Empty deformation grid");
    span(data, ptr(data, grid + 96)?, 32 * cells)?;
    // wheels() guarantees parent-before-child order. A marked parent has
    // already been checked back to the first marked joint in its chain.
    for (i, (name, parent)) in bones.iter().enumerate() {
        let at = markers + 48 * i;
        let flags = short(data, at)?;
        let cell = short(data, at + 8)?;
        ensure!(
            short(data, at + 2)? == *parent,
            "Wrong marker parent for {name}"
        );
        let inherits =
            flags & 0x200 != 0 && *parent < i && short(data, markers + 48 * parent)? & 0x200 != 0;
        if flags & 0x200 != 0 && !inherits {
            ensure!(
                flags & 1 != 0 && cell < cells,
                "Missing deformation cell at chain head {name}"
            );
        }
        ensure!(
            cell < cells || (cell == 0xffff && flags & 1 == 0),
            "Invalid deformation cell for {name}"
        );
    }
    let nodes = short(data, grid + 72)?;
    let root = if count == 1 {
        (nodes, cells)
    } else {
        let row = ptr(data, grid + 48)?;
        (short(data, row + 4)?, short(data, row + 8)?)
    };
    single_body_solver(data, grid, root.0, root.1)?;
    if long(data, grid + 240)? != 0 {
        let bodies =
            regions(data, grid, bones).context("Invalid deformation render map regions")?;
        render_map(data, grid, draw, secondary, &bodies)
            .context("Invalid deformation render map")?;
    }
    Ok(())
}

fn check_mounts(bones: &[(String, usize)], report: &mut Report) {
    let parents: BTreeMap<&str, &str> = bones
        .iter()
        .filter_map(|(name, parent)| bones.get(*parent).map(|p| (name.as_str(), p.0.as_str())))
        .collect();
    let sides = ["lf", "rf", "lr", "rr"];
    // The basic four-wheel rig may omit the entire attachment set. Other
    // axle arrangements do not follow this preset's shared rear suspension.
    let extended = sides
        .iter()
        .all(|side| parents.contains_key(format!("wheel_{side}").as_str()))
        && !parents.keys().any(|name| {
            name.starts_with("wheel_lm")
                || name.starts_with("wheel_rm")
                || (name.starts_with("wheel_") && name.ends_with("_inr"))
        })
        && sides.iter().any(|side| {
            ["spacer_sus", "spacer_wheel", "brakedisc"]
                .iter()
                .any(|part| parents.contains_key(format!("{part}_{side}").as_str()))
        });
    for side in sides {
        let camber = format!("camber_{side}");
        let turn = format!("wheel_turn_{side}");
        let mount = if side.ends_with('f') {
            turn.as_str()
        } else {
            camber.as_str()
        };
        let parent = |key: &str| parents.get(key).copied();
        let spacer = format!("spacer_sus_{side}");
        if extended {
            let suspension = if side.ends_with('f') {
                format!("suspension_{side}")
            } else {
                "suspension_r".to_owned()
            };
            for (child, expected) in [
                (spacer.clone(), suspension),
                (mount.to_owned(), spacer.clone()),
                (format!("spacer_wheel_{side}"), camber.clone()),
                (format!("brakedisc_{side}"), format!("hub_{side}")),
            ] {
                if parent(&child) != Some(expected.as_str()) {
                    report.diagnostics.push(format!("INCOMPLETE: expected {child} under {expected} in the four-wheel authoring layout"));
                }
            }
        }
        let axle = if parent(mount) == Some(&spacer) && side.ends_with('r') {
            parent(&spacer)
        } else {
            parent(mount)
        };
        if parent(&format!("wheel_{side}")) != Some(&camber)
            || parent(&format!("hub_{side}")) != Some(&camber)
            || (side.ends_with('f') && parent(&camber) != Some(&turn))
            || axle.is_none()
            || parent(&format!("wheel_{side}_drive")) != axle
        {
            report.diagnostics.push(format!("INCOMPLETE: {side} wheel, hub and drive hierarchy differs from the four-wheel authoring layout"));
        }
    }
}

// The resource loader relocates each texture name chain in place. Offline
// readers can follow a shared pointer twice, but a second relocation fails.
fn texture_ownership(data: &[u8], draw: usize) -> Result<()> {
    let group = ptr(data, draw + 16)?;
    let mut objects = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut claim = |handle: usize| -> Result<()> {
        let name = ptr(data, handle + 48)?;
        span(data, name, 16)?;
        ensure!(
            objects.insert(handle) && names.insert(name),
            "Shared texture handle or name"
        );
        Ok(())
    };
    if long(data, group + 8)? != 0 {
        let dictionary = ptr(data, group + 8)?;
        let list = ptr(data, dictionary + 48)?;
        for i in 0..short(data, dictionary + 56)? {
            claim(ptr(data, list + i * 8)?)?;
        }
    }
    let shaders = ptr(data, group + 16)?;
    let count = short(data, group + 24)?;
    ensure!((1..=4096).contains(&count), "Invalid shader count");
    for i in 0..count {
        let shader = ptr(data, shaders + 8 * i)?;
        if long(data, shader + 32)? == 0 {
            continue;
        }
        let params = ptr(data, shader + 32)?;
        let n = span(data, params + 1, 1)?[0] as usize;
        if n == 0 {
            continue;
        }
        let table = ptr(data, shader + 16)?;
        for j in 0..n {
            let at = table + (word(data, params + 12 + j * 8)? as usize / 4) * 8;
            if long(data, at)? != 0 {
                claim(ptr(data, at)?)?;
            }
        }
    }
    Ok(())
}

// The preview decoder reads the first list. Switch only that pointer in memory
// for each requested slot, reusing the meshlet, vertex and material validation.
fn geometry<const N: usize>(r: &mut Resource, draw: usize) -> Result<[usize; N]> {
    texture_ownership(&r.bytes[..r.virtual_size], draw)?;
    let mut counts = [0; N];
    let first = draw + 80;
    for (i, total) in counts.iter_mut().enumerate() {
        let src = first + 8 * i;
        let data = &r.bytes[..r.virtual_size];
        let list = ptr(data, src)?;
        ensure!(
            (1..=4096).contains(&short(data, list + 8)?),
            "Empty drawable slot {i}"
        );
        r.bytes.copy_within(src..src + 8, first);
        let mesh = model::decode(r, "loose", &mut Offline)
            .with_context(|| format!("Geometry slot {i}"))?;
        ensure!(
            mesh.warnings.is_empty(),
            "INCOMPLETE: slot {i}: {:?}",
            mesh.warnings
        );
        *total = mesh.meshes.iter().map(|m| m.indices.len() / 3).sum();
        ensure!(*total > 0, "INCOMPLETE: no supported triangles in slot {i}");
    }
    Ok(counts)
}

// A PSO link is a one-based block number and a byte offset within that block.
// Follow typed references from the root, never a search for the key in raw data.
struct Pso<'a> {
    root: u64,
    blocks: Vec<(u32, &'a [u8])>,
    types: BTreeMap<u32, usize>,
}
impl<'a> Pso<'a> {
    fn parse(data: &'a [u8]) -> Result<Self> {
        ensure!(
            span(data, 16, 4)? == b"0DRP" && word(data, 20)? == 122,
            "Invalid PSO header"
        );
        let count = short(data, 76)?;
        let n = short(data, 72)?;
        ensure!(
            (1..=4096).contains(&count) && (1..=4096).contains(&n),
            "Invalid PSO table counts"
        );
        let mut types = BTreeMap::new();
        let base = ptr(data, 40)?;
        for i in 0..n {
            let at = base + 32 * i;
            let fields = short(data, at + 30)?;
            if fields > 0 {
                span(data, ptr(data, at + 16)?, 16 * fields)?;
            }
            ensure!(
                types
                    .insert(word(data, at)?, word(data, at + 24)? as usize)
                    .is_none(),
                "Duplicate PSO type"
            );
        }
        let mut blocks = Vec::new();
        let base = ptr(data, 56)?;
        for i in 0..count {
            let at = base + 16 * i;
            let size = word(data, at + 4)? as usize;
            let bytes = if size == 0 {
                &data[..0]
            } else {
                span(data, ptr(data, at + 8)?, size)?
            };
            blocks.push((word(data, at)?, bytes));
        }
        let root = word(data, 32)? as u64;
        ensure!((1..=count as u64).contains(&root), "Invalid PSO root index");
        Ok(Self {
            root,
            blocks,
            types,
        })
    }
    fn resolve(&self, id: u64, kind: u32, size: usize) -> Result<&'a [u8]> {
        let index = (id & 0xfffff) as usize;
        ensure!(index > 0 && id >> 56 == 0, "Invalid PSO reference");
        let &(tag, data) = self.blocks.get(index - 1).context("Missing PSO block")?;
        ensure!(
            tag == kind,
            "Unexpected PSO block {tag:08X}, expected {kind:08X}"
        );
        span(data, (id >> 20) as usize, size)
    }
    fn typed(&self, id: u64, kind: u32, size: usize) -> Result<&'a [u8]> {
        ensure!(
            self.types.get(&kind) == Some(&size),
            "Missing or wrong PSO type {kind:08X}"
        );
        self.resolve(id, kind, size)
    }
    fn array(&self, row: &[u8], off: usize, kind: u32, stride: usize) -> Result<&'a [u8]> {
        let n = short(row, off + 8)?;
        ensure!(
            n > 0 && n == short(row, off + 10)?,
            "INCOMPLETE: invalid PSO array {kind:08X}"
        );
        self.resolve(long(row, off)?, kind, n * stride)
    }
    fn owner(&self, kind: u32, size: usize, stem: &str) -> Result<&'a [u8]> {
        let root = self.typed(self.root, 0xd25ffb01, 184)?;
        ensure!(
            word(root, 40)? == 1 && word(root, 44)? == 1,
            "Expected one metadata owner"
        );
        let list = self.resolve(long(root, 48)?, 7, 8)?;
        let row = self.typed(long(list, 0)?, kind, size)?;
        ensure!(
            long(row, 8)? == name64(stem),
            "Wrong metadata owner for {stem}"
        );
        Ok(row)
    }
    fn values(&self, row: &[u8], off: usize, kind: u32, stride: usize) -> Result<usize> {
        let count = word(row, off)? as usize;
        ensure!(
            (1..=65535).contains(&count) && word(row, off + 4)? as usize == count,
            "Invalid value count"
        );
        self.resolve(long(row, off + 8)?, kind, count * stride)?;
        Ok(count)
    }
    fn appearance(&self, stem: &str) -> Result<()> {
        let row = self.owner(0xf14244fd, 192, stem)?;
        let colors = self.array(row, 24, 0x8b464cf4, 64)?;
        let surfaces = self.array(row, 40, 0x578f6a03, 40)?;
        ensure!(
            colors.len() == 64 && surfaces.len() == 40 && word(colors, 52)? == word(surfaces, 32)?,
            "INCOMPLETE: expected one linked colour and surface set"
        );
        let n = self.values(colors, 0, 0x3d9aef8b, 12)?;
        for (src, field, kind, stride) in [
            (colors, 16, 0x13, 2),
            (colors, 32, 0x13, 2),
            (surfaces, 0, 0xf5908771, 36),
            (surfaces, 16, 0x13, 2),
            (row, 56, 0xb5feb11f, 6),
            (row, 88, 1, 1),
        ] {
            ensure!(
                self.values(src, field, kind, stride)? == n,
                "Mismatched surface table lengths"
            );
        }
        Ok(())
    }
    fn hull(&self, stem: &str) -> Result<()> {
        let row = self.owner(0x9db7742e, 80, stem)?;
        let grid = self.array(row, 16, 0xa8aa3845, 40)?;
        let points = self.array(row, 32, 0xc33a3557, 24)?;
        let ids = self.array(row, 48, 0x14, 4)?;
        self.array(row, 64, 0x504d1013, 48)?;
        let step = f32::from_bits(word(grid, 0)?);
        ensure!(
            grid.len() == 40
                && step.is_finite()
                && step > 0.
                && u64::from(word(grid, 8)?) * u64::from(word(grid, 12)?) == (ids.len() / 4) as u64,
            "Invalid hull grid"
        );
        let mut occupied = false;
        for id in ids.as_chunks::<4>().0 {
            let index = word(id, 0)?;
            if index != u32::MAX {
                ensure!((index as usize) < points.len() / 24, "Invalid hull point");
                occupied = true;
            }
        }
        ensure!(occupied, "INCOMPLETE: empty hull");
        Ok(())
    }
    fn interior(&self) -> Result<()> {
        // This type has no vehicle key; the only owner identity is the file stem.
        let root = self.typed(self.root, 0xec238d86, 48)?;
        for j in [0, 4, 8] {
            let lo = f32::from_bits(word(root, j)?);
            let hi = f32::from_bits(word(root, j + 16)?);
            ensure!(
                lo.is_finite() && hi.is_finite() && hi > lo,
                "Invalid interior extents"
            );
        }
        for item in self.array(root, 32, 0x2a27943c, 128)?.as_chunks::<128>().0 {
            let n = self.array(item, 16, 0x960fa692, 16)?.len() / 16;
            ensure!(
                self.array(item, 32, 0x7a8062ac, 4)?.len() / 4 == n
                    && self.array(item, 48, 0x789c82fa, 64)?.len() / 64 == n,
                "Inconsistent interior tree"
            );
            let vertices = self.array(item, 64, 0x33, 16)?.len() / 16;
            for idx in self.array(item, 80, 0xd4d0a753, 6)?.as_chunks::<2>().0 {
                ensure!(short(idx, 0)? < vertices, "Invalid interior triangle");
            }
        }
        Ok(())
    }
    fn map(
        &self,
        row: &[u8],
        off: usize,
        kind: u32,
        stride: usize,
    ) -> Result<BTreeMap<u32, &'a [u8]>> {
        let size = 16 + stride * 16;
        ensure!(
            word(row, off)? == 2 && self.types.get(&kind) == Some(&size),
            "Invalid handling bucket layout"
        );
        let pages = self.resolve(long(row, off + 8)?, kind, 2 * size)?;
        let mut values = BTreeMap::new();
        for (page, chunk) in pages.chunks_exact(size).enumerate() {
            for (slot, &control) in chunk[..16].iter().enumerate() {
                if control == 128 {
                    continue;
                }
                let entry = span(chunk, 16 + slot * stride, stride)?;
                let key = word(entry, 0)?;
                ensure!(
                    control as u32 == key & 127
                        && page == (key as usize >> 7) & 1
                        && values.insert(key, &entry[8..]).is_none(),
                    "Invalid handling key, bucket or duplicate"
                );
            }
        }
        ensure!(
            values.len() == word(row, off + 4)? as usize,
            "Handling map occupancy mismatch"
        );
        Ok(values)
    }
    fn handling(&self, stem: &str) -> Result<usize> {
        const KEYS: [u32; 6] = [
            0x64662362, 0xc6843454, 0x33cc3801, 0xa70e3a03, 0x4ff09a83, 0x535f18da,
        ];
        let row = self.owner(0xb027d799, 32, stem)?;
        let owners = self.map(row, 16, 0x101, 32)?;
        ensure!(owners.len() == 1, "INCOMPLETE: expected one handling owner");
        let owner = owners.get(&joaat(stem)).context("Wrong handling JOAAT")?;
        let modes = self.map(owner, 0, 0x103, 464)?;
        // Full six-mode maps occur with either flag. The nested map's count
        // and its occupied slots determine whether the curves are present.
        ensure!(owner[16] <= 1, "Invalid handling Boolean");
        for (&key, &m) in &modes {
            ensure!(
                KEYS.contains(&key) && word(m, 0)? == key,
                "Unregistered handling mode"
            );
            for i in 0..8 {
                ensure!(
                    f32::from_bits(word(m, 4 + 4 * i)?).is_finite(),
                    "Invalid handling scalar"
                );
            }
            for (i, n) in [4usize, 4, 2, 2, 4, 4, 0, 0, 4, 4].into_iter().enumerate() {
                let at = 40 + 40 * i;
                ensure!(
                    word(m, at + 32)? as usize == n,
                    "INCOMPLETE: wrong handling curve length"
                );
                for j in 0..n {
                    ensure!(
                        f64::from_bits(long(m, at + 8 * j)?).is_finite(),
                        "Invalid handling coefficient"
                    );
                }
            }
        }
        Ok(modes.len())
    }
}

fn inspect(
    r: &mut Resource,
    stem: &str,
    suffix: &str,
    report: &mut Report,
    fragments: &mut Fragments,
) -> Result<()> {
    let data = &r.bytes[..r.virtual_size];
    if suffix.ends_with(".zmt") {
        let db = Pso::parse(data)?;
        match suffix {
            "_vehicleinfostr.zmt" => db.appearance(stem)?,
            "_hullinfo.zmt" => db.hull(stem)?,
            "_interior_bounds.zmt" => db.interior()?,
            "_handlinginfo.zmt" => {
                let n = db.handling(stem)?;
                report.handling_modes = n;
                if n != 6 {
                    report.diagnostics.push(format!(
                        "INCOMPLETE: handlinginfo contains {n}/6 registered modes"
                    ));
                }
                report
                    .diagnostics
                    .push("Handling calibration and runtime behaviour unverified".into());
            }
            _ => bail!("Unknown metadata file"),
        }
    } else if let Some(part) = suffix.strip_suffix(".zft") {
        let expected = format!("{stem}{part}");
        let draw = ptr(data, 24)?;
        ensure!(
            label(data, 168)? == expected
                && ptr(data, 168)? == ptr(data, ptr(data, 16)? + 24)?
                && label(data, draw + 168)? == format!("{expected}.#ft"),
            "Wrong ZFT fragment, archetype or drawable ID"
        );
        let bones = wheels(data, draw)?;
        let materials = physics(data, bones.len()).context("Invalid fragment physics")?;
        let panes = shatter_maps(r, draw, bones.len()).context("Invalid window shatter map")?;
        let file = format!("{expected}.zft");
        report.shatter_maps.insert(file.clone(), panes.len());
        let missing = materials
            .unflagged_windows
            .iter()
            .filter(|j| !panes.contains(*j))
            .count();
        if missing > 0 {
            report.diagnostics.push(format!("Review {file}. {missing} glass primitives have no shatter map and no high material flag."));
        }
        if !materials.boxes.is_empty()
            || !materials.discs.is_empty()
            || !materials.triangles.is_empty()
        {
            if materials.boxes.len() == 1
                && let Some(n) = materials.boxes.get(&0)
            {
                report.diagnostics.push(format!(
                    "Review {file}. All {n} collision boxes use material 0x0000. Check whether the default is intentional."
                ));
            }
            report.collision_materials.insert(file, materials);
        }
        if part.is_empty() {
            deformation(data, &bones, draw, &fragments.secondary)
                .context("Invalid Base deformation")?;
        } else {
            // Defer this check until Base confirms that a render map is required.
            fragments.secondary.push(if long(data, 232)? == 0 {
                drawable_link(data, draw).ok()
            } else {
                None
            });
        }
        if let Some(other) = &fragments.skeleton {
            ensure!(
                other == &bones,
                "Different bone hierarchy across vehicle fragments"
            );
        } else {
            check_mounts(&bones, report);
            fragments.skeleton = Some(bones);
        }
        match part {
            "_hi" => report.triangles[0] = geometry::<1>(r, draw)?[0],
            "_mid" => report.triangles[1..3].copy_from_slice(&geometry::<2>(r, draw)?),
            "" => report.triangles[3] = geometry::<1>(r, draw)?[0],
            _ => bail!("Unknown fragment"),
        }
    } else {
        let part = suffix.strip_suffix(".zdr").context("Unknown drawable")?;
        ensure!(
            label(data, 168)? == format!("{stem}{part}.#dr"),
            "Wrong ZDR label"
        );
        let table = ptr(data, ptr(data, 16)? + 8)?;
        let texture = ptr(data, ptr(data, table + 48)?)?;
        let name = format!("{stem}_distant");
        ensure!(
            short(data, table + 56)? == 1
                && word(data, ptr(data, table + 32)?)? == joaat(&name)
                && long(data, ptr(data, texture + 48)? + 8)? == name64(&name),
            "Wrong distant texture identity"
        );
        let counts = geometry::<3>(r, 0)?;
        ensure!(
            counts[0] > counts[1] && counts[1] > counts[2],
            "Expected three progressive distant LODs"
        );
        report.batches[usize::from(part.starts_with("_pickup"))] = counts;
    }
    Ok(())
}

const FILES: [(&str, u32); 9] = [
    ("_hi.zft", 0x1f62),
    ("_mid.zft", 0x1f62),
    (".zft", 0x1f62),
    ("_batchlod.zdr", 0x1fb1),
    ("_pickup_batchlod.zdr", 0x1fb1),
    ("_interior_bounds.zmt", 0x1f03),
    ("_hullinfo.zmt", 0x1f03),
    ("_vehicleinfostr.zmt", 0x1f03),
    ("_handlinginfo.zmt", 0x1f03),
];

/// Inspect nine files without following symlinks to another package or loading a game.
/// A structurally readable but uncalibrated package carries INCOMPLETE diagnostics.
pub fn check(folder: &Path, stem: &str) -> Result<Report> {
    ensure!(
        (1..=48).contains(&stem.len())
            && stem.as_bytes()[0].is_ascii_lowercase()
            && stem
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            && !matches!(stem, "aux" | "con" | "nul" | "prn")
            && !(stem.len() == 4
                && (stem.starts_with("com") || stem.starts_with("lpt"))
                && matches!(stem.as_bytes()[3], b'1'..=b'9')),
        "Invalid vehicle ID"
    );
    ensure!(
        folder.symlink_metadata()?.is_dir(),
        "Expected a loose vehicle folder"
    );
    let missing: Vec<_> = FILES
        .iter()
        .map(|(suffix, _)| format!("{stem}{suffix}"))
        .filter(|file| !folder.join(file).is_file())
        .collect();
    ensure!(
        missing.is_empty(),
        "INCOMPLETE: missing {}",
        missing.join(", ")
    );
    let mut report = Report::default();
    let mut fragments = Fragments::default();
    for (suffix, version) in FILES {
        let file = format!("{stem}{suffix}");
        let mut resource = read(&folder.join(&file), version).with_context(|| file.clone())?;
        inspect(&mut resource, stem, suffix, &mut report, &mut fragments).with_context(|| file)?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controls(extended: bool) -> Vec<(String, usize)> {
        let mut bones = vec![("chassis".to_owned(), 65535)];
        let mut add = |name: String, parent| {
            bones.push((name, parent));
            bones.len() - 1
        };
        let rear = add("suspension_r".into(), 0);
        for side in ["lf", "rf", "lr", "rr"] {
            let front = side.ends_with('f');
            let axle = if front {
                add(format!("suspension_{side}"), 0)
            } else {
                rear
            };
            let spacer = if extended {
                add(format!("spacer_sus_{side}"), axle)
            } else {
                axle
            };
            let upright = if front {
                add(format!("wheel_turn_{side}"), spacer)
            } else {
                spacer
            };
            let camber = add(format!("camber_{side}"), upright);
            let hub = add(format!("hub_{side}"), camber);
            add(format!("wheel_{side}"), camber);
            add(
                format!("wheel_{side}_drive"),
                if front { spacer } else { axle },
            );
            if extended {
                add(format!("spacer_wheel_{side}"), camber);
                add(format!("brakedisc_{side}"), hub);
            }
        }
        bones
    }

    #[test]
    fn wheel_anchors_are_optional_as_a_set() {
        let diagnostics = |bones: &[(String, usize)]| {
            let mut report = Report::default();
            check_mounts(bones, &mut report);
            report.diagnostics
        };
        assert!(diagnostics(&controls(false)).is_empty());
        let complete = controls(true);
        assert!(diagnostics(&complete).is_empty());
        let mut multi_axle = controls(false);
        multi_axle.push(("wheel_lm1".to_owned(), 0));
        multi_axle.push(("brakedisc_lf".to_owned(), 0));
        assert!(diagnostics(&multi_axle).is_empty());
        for key in [
            "brakedisc_rr",
            "spacer_wheel_lf",
            "spacer_sus_rf",
            "spacer_sus_lr",
        ] {
            let mut broken = complete.clone();
            let i = broken.iter().position(|(name, _)| name == key).unwrap();
            broken[i].1 = 0;
            assert!(!diagnostics(&broken).is_empty(), "wrong parent of {key}");
            broken[i].0 = "unrelated".to_owned();
            assert!(!diagnostics(&broken).is_empty(), "missing {key}");
        }
    }
}
