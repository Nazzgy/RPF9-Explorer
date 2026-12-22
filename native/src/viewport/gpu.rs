//! OpenGL 3.3 renderer. The callback runs on eframe's GL thread. The UI
//! supplies the scissor and viewport and restores its own painter afterwards.
use super::{Camera, shaders, validate_image};
use crate::types::{ImageData, Model, Vertex};
use anyhow::{Result, anyhow, ensure};
use eframe::glow::{self, Context, HasContext};
use glam::Vec2;
use std::collections::HashMap;
use std::mem::{offset_of, size_of};
use std::sync::{Arc, Weak};

struct Draw {
    first_byte: i32,
    base_vertex: i32,
    count: i32,
    diffuse: Option<u64>,
    glass: bool,
}

#[derive(Default)]
pub(super) struct Scene {
    gl: Weak<Context>,
    background: Option<glow::Program>,
    surface: Option<glow::Program>,
    vao: Option<glow::VertexArray>,
    vertices: Option<glow::Buffer>,
    indices: Option<glow::Buffer>,
    draws: Vec<Draw>,
    maps: HashMap<u64, glow::Texture>,
}

fn program(gl: &Context, vertex: &str, fragment: &str) -> Result<glow::Program> {
    // SAFETY: all handles are allocated in the current GL context. Shader
    // references survive delete until the program is unlinked or deleted.
    unsafe {
        let program = gl.create_program().map_err(|s| anyhow!(s))?;
        let compile = |kind, source| -> Result<()> {
            let shader = gl.create_shader(kind).map_err(|s| anyhow!(s))?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            let result = if gl.get_shader_compile_status(shader) {
                gl.attach_shader(program, shader);
                Ok(())
            } else {
                Err(anyhow!("{}", gl.get_shader_info_log(shader)))
            };
            gl.delete_shader(shader);
            result
        };
        let build = || -> Result<()> {
            compile(glow::VERTEX_SHADER, vertex)?;
            compile(glow::FRAGMENT_SHADER, fragment)?;
            gl.link_program(program);
            ensure!(
                gl.get_program_link_status(program),
                "{}",
                gl.get_program_info_log(program)
            );
            Ok(())
        };
        if let Err(e) = build() {
            gl.delete_program(program);
            return Err(e);
        }
        Ok(program)
    }
}

impl Scene {
    pub(super) fn clear(&mut self) {
        if let Some(gl) = self.gl.upgrade() {
            self.free_geometry(&gl);
        }
    }

    fn free_geometry(&mut self, gl: &Context) {
        // SAFETY: resources have a single owner and are deleted on the GL thread.
        unsafe {
            if let Some(vao) = self.vao.take() {
                gl.delete_vertex_array(vao);
            }
            if let Some(buffer) = self.vertices.take() {
                gl.delete_buffer(buffer);
            }
            if let Some(buffer) = self.indices.take() {
                gl.delete_buffer(buffer);
            }
            for (_, map) in self.maps.drain() {
                gl.delete_texture(map);
            }
        }
        self.draws.clear();
    }

    pub(super) fn destroy(&mut self, gl: &Context) {
        self.free_geometry(gl);
        // SAFETY: the programs belong to this window's current context.
        unsafe {
            if let Some(p) = self.background.take() {
                gl.delete_program(p);
            }
            if let Some(p) = self.surface.take() {
                gl.delete_program(p);
            }
        }
    }

    fn load(&mut self, gl: &Context, model: &Model) -> Result<()> {
        self.free_geometry(gl);
        if self.background.is_none() {
            self.background = Some(program(gl, shaders::BACKGROUND, shaders::BACKDROP)?);
            self.surface = Some(program(gl, shaders::VERTEX, shaders::SURFACE)?);
        }
        let mut v_bytes = 0i32;
        let mut i_bytes = 0i32;
        for mesh in &model.meshes {
            ensure!(
                mesh.indices.len() % 3 == 0
                    && mesh
                        .indices
                        .iter()
                        .all(|&index| (index as usize) < mesh.vertices.len()),
                "Invalid model triangle data"
            );
            self.draws.push(Draw {
                first_byte: i_bytes,
                base_vertex: v_bytes / size_of::<Vertex>() as i32,
                count: mesh.indices.len().try_into()?,
                diffuse: mesh.diffuse,
                glass: mesh.glass,
            });
            v_bytes = i32::try_from(v_bytes as usize + size_of_val(mesh.vertices.as_slice()))?;
            i_bytes = i32::try_from(i_bytes as usize + size_of_val(mesh.indices.as_slice()))?;
        }
        ensure!(i_bytes > 0, "No triangles to display");
        // SAFETY: Vertex is repr(C) and Pod. The checked byte ranges above
        // cover every mesh, and indices are local to the corresponding mesh.
        unsafe {
            self.vao = Some(gl.create_vertex_array().map_err(|s| anyhow!(s))?);
            self.vertices = Some(gl.create_buffer().map_err(|s| anyhow!(s))?);
            self.indices = Some(gl.create_buffer().map_err(|s| anyhow!(s))?);
            gl.bind_vertex_array(self.vao);
            gl.bind_buffer(glow::ARRAY_BUFFER, self.vertices);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, self.indices);
            gl.buffer_data_size(glow::ARRAY_BUFFER, v_bytes, glow::STATIC_DRAW);
            gl.buffer_data_size(glow::ELEMENT_ARRAY_BUFFER, i_bytes, glow::STATIC_DRAW);
            check(gl)?;
            let stride = size_of::<Vertex>() as i32;
            for (draw, mesh) in self.draws.iter().zip(&model.meshes) {
                gl.buffer_sub_data_u8_slice(
                    glow::ARRAY_BUFFER,
                    draw.base_vertex * stride,
                    bytemuck::cast_slice(&mesh.vertices),
                );
                gl.buffer_sub_data_u8_slice(
                    glow::ELEMENT_ARRAY_BUFFER,
                    draw.first_byte,
                    bytemuck::cast_slice(&mesh.indices),
                );
            }
            for (slot, count, offset) in [
                (0, 3, offset_of!(Vertex, pos)),
                (1, 3, offset_of!(Vertex, normal)),
                (2, 2, offset_of!(Vertex, uv)),
                (3, 3, offset_of!(Vertex, color)),
            ] {
                gl.enable_vertex_attrib_array(slot);
                gl.vertex_attrib_pointer_f32(
                    slot,
                    count,
                    glow::FLOAT,
                    false,
                    stride,
                    offset as i32,
                );
            }
            self.draws.sort_by_key(|d| d.glass);
        }
        check(gl)
    }

    fn upload(&mut self, gl: &Context, key: u64, image: &ImageData) -> Result<()> {
        validate_image(image)?;
        // SAFETY: the slice size was checked against the upload dimensions.
        unsafe {
            let map = gl.create_texture().map_err(|s| anyhow!(s))?;
            if let Some(old) = self.maps.insert(key, map) {
                gl.delete_texture(old);
            }
            gl.bind_texture(glow::TEXTURE_2D, Some(map));
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                image.width as i32,
                image.height as i32,
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&image.rgba)),
            );
            gl.generate_mipmap(glow::TEXTURE_2D);
        }
        check(gl)
    }

    pub(super) fn paint(
        &mut self,
        gl: &Arc<Context>,
        model: Option<Arc<Model>>,
        maps: &mut HashMap<u64, Arc<ImageData>>,
        camera: Camera,
        size: Vec2,
        textured: bool,
    ) -> Result<()> {
        self.gl = Arc::downgrade(gl);
        if let Some(model) = model {
            self.load(gl, &model)?;
        }
        for (key, image) in maps.drain() {
            self.upload(gl, key, &image)?;
        }
        let (Some(back), Some(surface), Some(vao)) = (self.background, self.surface, self.vao)
        else {
            return Ok(());
        };
        let [right, up, eye] = camera.basis();
        let frame = camera.frame(size);
        let shift = camera.offset;
        // SAFETY: the callback owns the currently bound GL viewport and the
        // buffers and programs were created using this context in load().
        unsafe {
            gl.disable(glow::BLEND);
            gl.depth_mask(true);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.bind_vertex_array(Some(vao));
            gl.use_program(Some(back));
            for (name, v) in [
                ("rightAxis", right),
                ("upAxis", up),
                ("eye", eye),
                ("extents", camera.shape),
            ] {
                gl.uniform_3_f32(gl.get_uniform_location(back, name).as_ref(), v.x, v.y, v.z);
            }
            gl.uniform_2_f32(
                gl.get_uniform_location(back, "frame").as_ref(),
                frame.x,
                frame.y,
            );
            gl.uniform_2_f32(
                gl.get_uniform_location(back, "shift").as_ref(),
                shift.x,
                shift.y,
            );
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            gl.enable(glow::DEPTH_TEST);
            gl.use_program(Some(surface));
            let uniform = |name| gl.get_uniform_location(surface, name);
            gl.uniform_matrix_4_f32_slice(
                uniform("mvp").as_ref(),
                false,
                &camera.matrix(size).to_cols_array(),
            );
            gl.uniform_3_f32(uniform("eye").as_ref(), eye.x, eye.y, eye.z);
            gl.uniform_1_i32(uniform("diffuse").as_ref(), 0);
            let glass = uniform("glass");
            let mapped = uniform("mapped");
            let mut blending = false;
            for part in &self.draws {
                if part.glass && !blending {
                    gl.enable(glow::BLEND);
                    gl.blend_func_separate(
                        glow::SRC_ALPHA,
                        glow::ONE_MINUS_SRC_ALPHA,
                        glow::ONE,
                        glow::ONE_MINUS_SRC_ALPHA,
                    );
                    gl.depth_mask(false);
                    blending = true;
                }
                let map = part
                    .diffuse
                    .filter(|_| textured)
                    .and_then(|k| self.maps.get(&k))
                    .copied();
                gl.uniform_1_i32(glass.as_ref(), part.glass as i32);
                gl.uniform_1_i32(mapped.as_ref(), map.is_some() as i32);
                gl.bind_texture(glow::TEXTURE_2D, map);
                gl.draw_elements_base_vertex(
                    glow::TRIANGLES,
                    part.count,
                    glow::UNSIGNED_INT,
                    part.first_byte,
                    part.base_vertex,
                );
            }
            gl.depth_mask(true);
            gl.disable(glow::DEPTH_TEST);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
        }
        check(gl)
    }
}

fn check(gl: &Context) -> Result<()> {
    // SAFETY: called only from the active paint callback.
    let code = unsafe { gl.get_error() };
    ensure!(code == glow::NO_ERROR, "OpenGL error 0x{code:04x}");
    Ok(())
}
