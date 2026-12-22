use super::*;

fn unpack_normal(raw: u32, format: u8) -> Vec3 {
    let bits = if raw >> 31 != 0 || format == 24 {
        10
    } else {
        8
    };
    let mask = (1u32 << bits) - 1;
    let component = |shift: u32| ((raw >> shift) & mask) as f32 * 2.0 / (mask as f32) - 1.0;
    let mut x = component(0);
    let mut y = component(bits);
    let z = if format == 24 {
        component(20)
    } else {
        let z = 1.0 - x.abs() - y.abs();
        x += x.signum() * z.min(0.0);
        y += y.signum() * z.min(0.0);
        z
    };
    Vec3::new(x, y, z)
}

impl Reader<'_> {
    fn indices(&self, g: usize) -> Result<Vec<u32>> {
        let ib = self.ptr(self.ptr(g + 64)?)?;
        let addr = self.physical(ib + 24)?;
        let count = self.short(addr)?;
        let triangles = self.word(addr + 4)? as usize;
        let refs = self.word(addr + 8)? as usize;
        ensure!(
            count > 0 && (1..=4_000_000).contains(&triangles) && (1..=16_000_000).contains(&refs),
            "Invalid meshlet counts"
        );
        let start = addr + 12 + count * 16;
        let table = start + 4 * triangles;
        let size = self.word(ib + 8)? as usize * (self.short(ib + 12)? & 4095);
        let width = if size != 0 && table + 2 * refs > addr + size {
            4
        } else {
            2
        };
        ensure!(
            table + width * refs <= self.data.len(),
            "Truncated meshlet buffer"
        );
        ensure!(self.word(addr + 16)? == 0, "Invalid first meshlet");
        let mut result = Vec::with_capacity(triangles * 3);
        let (mut vertex, mut tri) = (0, 0);
        for i in 1..=count {
            // The writer stores two independent cumulative 16-bit offsets,
            // each of which can wrap multiple times within a geometry.
            let (v_end, t_end) = if i == count {
                (refs, triangles)
            } else {
                let p = addr + 16 + i * 16;
                let extend = |prev: usize, x: usize| prev + (x.wrapping_sub(prev) & 65535);
                (
                    extend(vertex, self.short(p)?),
                    extend(tri, self.short(p + 2)?),
                )
            };
            ensure!(v_end <= refs && t_end <= triangles, "Invalid meshlet spans");
            for j in tri..t_end {
                let packed = self.word(start + 4 * j)?;
                for shift in [0, 7, 14] {
                    let index = vertex + ((packed >> shift) & 127u32) as usize;
                    ensure!(index < v_end, "Invalid local index");
                    let p = table + width * index;
                    result.push(if width == 4 {
                        self.word(p)?
                    } else {
                        self.short(p)? as u32
                    });
                }
            }
            (vertex, tri) = (v_end, t_end);
        }
        Ok(result)
    }

    pub(super) fn mesh(
        &self,
        g: usize,
        material: &Shader,
        paint: Option<&[[f32; 3]]>,
        budget: &mut Budget,
        copies: usize,
    ) -> Result<Mesh> {
        let indices = self.indices(g)?;
        let n = *indices.iter().max().context("Empty mesh")? as usize + 1;
        budget.add(n, indices.len() / 3, copies)?;
        let vb = self.ptr(g + 8)?;
        let data = self.physical(vb + 24)?;
        let desc = self.ptr(vb + 64)?;
        ensure!(desc + 289 <= self.end, "Truncated vertex descriptor");
        let channel = |i: usize| -> Result<(usize, usize, u8)> {
            let width = self.byte(desc + 208 + i)? as usize;
            let at = data + self.word(desc + 4 * i)? as usize;
            if width > 0 {
                ensure!(at + n * width <= self.data.len(), "Truncated vertex data");
            }
            Ok((at, width, self.byte(desc + 260 + i)?))
        };
        let (pos, stride, _) = channel(0)?;
        let (normal, nw, fmt) = channel(4)?;
        let (color, cw, _) = channel(24)?;
        let (uv, uw, _) = channel(28)?;
        ensure!(
            matches!(stride, 8 | 12) && matches!(nw, 0 | 4 | 12) && matches!(uw, 0 | 4 | 8),
            "Unsupported vertex layout"
        );
        let quantized = if stride == 8 {
            let axis = self.word(data + 108)?;
            ensure!(axis <= 2, "Invalid position axis order");
            Some((self.vec3(data + 96)?, self.vec3(data + 112)?, axis))
        } else {
            None
        };
        let maps = &material.maps;
        let layered = maps.contains_key(&LAYER);
        let diffuse = maps
            .get(&DIFFUSE)
            .or_else(|| {
                if layered {
                    None
                } else {
                    maps.get(&LAYER_DIFFUSE)
                }
            })
            .copied();
        let tint = paint.filter(|_| diffuse.is_none() && layered && cw == 4);
        let diffuse = diffuse.filter(|_| uw != 0);
        let mut vertices = Vec::with_capacity(n);
        for i in 0..n {
            let point = if let Some((base, step, axis)) = quantized {
                let w = self.long(pos + 8 * i)?;
                let a = (w >> 8) & 0xffffff;
                let b = ((w >> 24) & 0xffff00) | (w & 255);
                let c = w >> 48;
                let v = Vec3::new(a as f32, b as f32, c as f32) * step + base;
                match axis {
                    0 => Vec3::new(v.z, v.y, v.x),
                    1 => Vec3::new(v.y, v.z, v.x),
                    _ => v,
                }
            } else {
                self.vec3(pos + 12 * i)?
            };
            let norm = match nw {
                0 => Vec3::ZERO,
                12 => self.vec3(normal + 12 * i)?,
                _ => unpack_normal(self.word(normal + 4 * i)?, fmt),
            };
            let st = match uw {
                0 => [0., 0.],
                4 => [
                    self.short(uv + 4 * i)? as i16 as f32 / 8192.,
                    1. - self.short(uv + 4 * i + 2)? as i16 as f32 / 8192.,
                ],
                _ => [self.float(uv + 8 * i)?, 1. - self.float(uv + 8 * i + 4)?],
            };
            let rgb = if let Some(palette) = tint {
                *palette
                    .get(self.byte(color + 4 * i + 3)? as usize)
                    .context("Invalid paint index")?
            } else if diffuse.is_some() {
                [1.; 3]
            } else {
                [0.50, 0.55, 0.61]
            };
            ensure!(
                point.is_finite() && norm.is_finite() && st.iter().all(|v| v.is_finite()),
                "Invalid vertex attributes"
            );
            vertices.push(Vertex {
                pos: point.to_array(),
                normal: norm.normalize_or_zero().to_array(),
                uv: st,
                color: rgb,
            });
        }
        if nw == 0 {
            for tri in indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| Vec3::from_array(vertices[i as usize].pos));
                let face = (b - a).cross(c - a);
                for &index in tri {
                    let v = &mut vertices[index as usize];
                    v.normal = (Vec3::from_array(v.normal) + face).to_array();
                }
            }
            for v in &mut vertices {
                v.normal = Vec3::from_array(v.normal)
                    .try_normalize()
                    .unwrap_or(Vec3::Z)
                    .to_array();
            }
        }
        Ok(Mesh {
            vertices,
            indices,
            diffuse,
            glass: GLASS.contains(&material.effect),
        })
    }
}
