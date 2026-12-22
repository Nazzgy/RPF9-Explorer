//! Windows offscreen integration checks. A private, never-shown window supplies
//! the WGL device context. All drawing targets a separate color/depth FBO.

use anyhow::{Result, anyhow, ensure};
use eframe::{
    egui,
    glow::{self, HasContext},
};
use std::{
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::{
        Gdi::{GetDC, HDC, ReleaseDC},
        OpenGL::{
            ChoosePixelFormat, HGLRC, PFD_DOUBLEBUFFER, PFD_DRAW_TO_WINDOW, PFD_SUPPORT_OPENGL,
            PFD_TYPE_RGBA, PIXELFORMATDESCRIPTOR, SetPixelFormat, wglCreateContext,
            wglDeleteContext, wglGetCurrentContext, wglGetCurrentDC, wglGetProcAddress,
            wglMakeCurrent,
        },
    },
    System::LibraryLoader::{GetModuleHandleA, GetProcAddress},
    UI::WindowsAndMessaging::{
        CreateWindowExA, DestroyWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    },
};

// This owner stays on its creator thread, even on an early return.
struct HiddenContext {
    window: HWND,
    dc: HDC,
    rc: HGLRC,
    previous: (HDC, HGLRC),
}

impl HiddenContext {
    fn open() -> Result<Self> {
        // SAFETY: STATIC is a predefined Win32 class. Neither WS_VISIBLE,
        // ShowWindow nor any swap is used. Each handle is checked on creation.
        unsafe {
            let mut hidden = Self {
                window: CreateWindowExA(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    c"STATIC".as_ptr().cast(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    null_mut(),
                    null_mut(),
                    GetModuleHandleA(null()),
                    null(),
                ),
                dc: null_mut(),
                rc: null_mut(),
                previous: (wglGetCurrentDC(), wglGetCurrentContext()),
            };
            ensure!(
                !hidden.window.is_null(),
                "Cannot allocate a hidden WGL window"
            );
            hidden.dc = GetDC(hidden.window);
            ensure!(!hidden.dc.is_null(), "No WGL device context");
            let format = PIXELFORMATDESCRIPTOR {
                nSize: size_of::<PIXELFORMATDESCRIPTOR>() as u16,
                nVersion: 1,
                dwFlags: PFD_DRAW_TO_WINDOW | PFD_SUPPORT_OPENGL | PFD_DOUBLEBUFFER,
                iPixelType: PFD_TYPE_RGBA,
                cColorBits: 32,
                cAlphaBits: 8,
                cDepthBits: 24,
                ..Default::default()
            };
            let index = ChoosePixelFormat(hidden.dc, &format);
            ensure!(
                index != 0 && SetPixelFormat(hidden.dc, index, &format) != 0,
                "No OpenGL pixel format"
            );
            hidden.rc = wglCreateContext(hidden.dc);
            ensure!(
                !hidden.rc.is_null() && wglMakeCurrent(hidden.dc, hidden.rc) != 0,
                "Cannot activate the WGL context"
            );
            Ok(hidden)
        }
    }

    fn load(&self) -> Result<Arc<glow::Context>> {
        // SAFETY: opengl32.dll is linked above, and WGL lookups use this
        // thread's current DC. Windows exports OpenGL 1.1 functions separately.
        unsafe {
            let dll = GetModuleHandleA(c"opengl32.dll".as_ptr().cast());
            ensure!(!dll.is_null(), "OpenGL runtime unavailable");
            let gl = glow::Context::from_loader_function_cstr(|name| {
                let ptr = name.as_ptr().cast();
                wglGetProcAddress(ptr)
                    .filter(|f| !matches!(*f as usize, 0..=3 | usize::MAX))
                    .or_else(|| GetProcAddress(dll, ptr))
                    .map_or(null(), |f| f as *const _)
            });
            let version = gl.version();
            ensure!(
                !version.is_embedded && (version.major, version.minor) >= (3, 3),
                "OpenGL 3.3 desktop is required, driver returned {version:?}"
            );
            Ok(Arc::new(gl))
        }
    }
}

impl Drop for HiddenContext {
    fn drop(&mut self) {
        // SAFETY: restore the old context before disposing the WGL surface.
        // Deleting this private context releases any remaining GL objects.
        unsafe {
            if !self.rc.is_null() {
                if wglGetCurrentContext() == self.rc {
                    wglMakeCurrent(self.previous.0, self.previous.1);
                }
                wglDeleteContext(self.rc);
            }
            if !self.dc.is_null() {
                ReleaseDC(self.window, self.dc);
            }
            if !self.window.is_null() {
                DestroyWindow(self.window);
            }
        }
    }
}

/// Render three frames with a fresh egui context so font uploads, layout
/// and paint callbacks can settle. Create fresh view state per invocation.
pub fn render(
    mut draw: impl FnMut(&egui::Context),
    width: u32,
    height: u32,
) -> Result<egui::ColorImage> {
    ensure!(
        width > 0 && height > 0 && width <= 8192 && height <= 8192 && width * height <= 16_777_216,
        "Invalid offscreen dimensions"
    );
    let hidden = HiddenContext::open()?;
    let gl = hidden.load()?;
    let mut painter = egui_glow::Painter::new(gl.clone(), "", None, false)
        .map_err(|e| anyhow!("Could not initialise egui painter: {e:?}"))?;
    // SAFETY: all GL resources are local to the active private WGL context.
    // A renderbuffer target works regardless of desktop size or occlusion.
    unsafe {
        let target = gl.create_framebuffer().map_err(|s| anyhow!(s))?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
        for (attachment, format) in [
            (glow::COLOR_ATTACHMENT0, glow::RGBA8),
            (glow::DEPTH_ATTACHMENT, glow::DEPTH_COMPONENT24),
        ] {
            let buffer = gl.create_renderbuffer().map_err(|s| anyhow!(s))?;
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
            gl.renderbuffer_storage(glow::RENDERBUFFER, format, width as i32, height as i32);
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                attachment,
                glow::RENDERBUFFER,
                Some(buffer),
            );
        }
        ensure!(
            gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE,
            "Incomplete offscreen framebuffer"
        );
    }
    let ctx = egui::Context::default();
    let size = [width, height];
    for frame in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width as f32, height as f32),
            )),
            time: Some(frame as f64 / 60.),
            ..Default::default()
        };
        let out = ctx.run(input, &mut draw);
        let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
        painter.clear(size, [0.06, 0.08, 0.1, 1.]);
        painter.paint_and_update_textures(size, out.pixels_per_point, &shapes, &out.textures_delta);
    }
    // read_screen_rgba handles the GL bottom-left to egui top-left conversion.
    let screenshot = painter.read_screen_rgba(size);
    painter.destroy();
    Ok(screenshot)
}

#[test]
#[ignore = "requires a Windows OpenGL 3.3 driver"]
fn textured_viewport_and_readback_orientation() {
    use crate::{
        types::{ImageData, Mesh, Model, Vertex},
        viewport::Viewport,
    };
    use glam::Vec3;
    let (a, b) = (123_f32.to_radians(), 18_f32.to_radians());
    let right = Vec3::new(a.cos(), a.sin(), 0.);
    let up = Vec3::new(-a.sin() * b.sin(), a.cos() * b.sin(), b.cos());
    let vertices = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(x, y)| Vertex {
        pos: (right * x + up * y).to_array(),
        normal: right.cross(up).to_array(),
        uv: [(x + 1.) / 2., (y + 1.) / 2.],
        color: [1.; 3],
    });
    let mut view = Viewport::default();
    view.set_model(Arc::new(Model {
        meshes: vec![Mesh {
            vertices: vertices.to_vec(),
            indices: vec![0, 1, 2, 2, 3, 0],
            diffuse: Some(2),
            glass: false,
        }],
        ..Default::default()
    }));
    let rgba = (0..256)
        .flat_map(|i| {
            if i < 128 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        })
        .collect();
    view.set_texture(
        2,
        Arc::new(ImageData {
            width: 16,
            height: 16,
            rgba,
            ..Default::default()
        }),
    );
    let image = render(
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| view.show(ui, true));
        },
        192,
        192,
    )
    .unwrap();
    assert_eq!(view.error(), None);
    let top = image[(96, 70)];
    let bottom = image[(96, 122)];
    assert!(top.r().saturating_sub(top.b()) > 60, "{top:?}");
    assert!(bottom.b().saturating_sub(bottom.r()) > 60, "{bottom:?}");
}
