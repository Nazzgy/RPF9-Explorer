"""Z-up model inspection. The widget only touches GPU resources in its Qt context."""
from math import cos, sin, radians, pi

import moderngl as gl
import numpy as np
from PySide6.QtCore import Qt
from PySide6.QtOpenGLWidgets import QOpenGLWidget
from PySide6.QtWidgets import QLabel, QVBoxLayout

from .types import Model


class Camera:
    """Orthographic orbit around the model's bounds, with screen-space panning."""

    def __init__(self, model):
        bounds = [m.vertices[:, :3] for m in model.meshes if len(m.vertices)] if model else []
        if bounds:
            low = np.min([v.min(axis=0) for v in bounds], axis=0).astype(float)
            high = np.max([v.max(axis=0) for v in bounds], axis=0).astype(float)
        else:
            low, high = -np.ones(3), np.ones(3)
        self.center = (low + high) / 2
        extents = (high - low) / 2
        self.radius = max(1e-6, np.linalg.norm(extents))
        self.shape = extents / self.radius
        self.reset()

    def reset(self):
        self.yaw, self.pitch = radians(123), radians(18)
        # Fit the opening pose only. Refitting after orbit changes the zoom.
        self.fit_extents = np.abs(self.basis()[:2]) @ self.shape
        self.offset = np.zeros(2)
        self.scale = 1.

    def orbit(self, dx, dy):
        self.yaw = (self.yaw - dx * .009) % (2 * pi)
        self.pitch = max(-1.565, min(1.565, self.pitch + dy * .009))

    def pan(self, dx, dy, width, height):
        self.offset += np.array([dx, -dy]) * 2. / np.maximum(1, [width, height])

    def zoom(self, steps):
        self.scale = max(.08, min(100., self.scale * 1.16 ** max(-80., min(80., steps))))

    def basis(self):
        a, b = self.yaw, self.pitch
        return np.array([[cos(a), sin(a), 0],
                         [-sin(a)*sin(b), cos(a)*sin(b), cos(b)],
                         [sin(a)*cos(b), -cos(a)*cos(b), sin(b)]])

    def frame(self, width, height):
        size = np.maximum(1, [width, height])
        span = max(np.max(self.fit_extents / size), .05 / size.min())
        return size * span / (.84 * self.scale)

    def matrix(self, width, height):
        frame = self.frame(width, height)
        m = np.eye(4)
        m[:3, :3] = self.basis() / self.radius
        m[:3, 3] = -m[:3, :3] @ self.center
        m[:2] /= frame[:, None]
        m[:2, 3] += self.offset
        m[2] *= -.8
        return m


_BACKGROUND = """
#version 330
out vec2 uv;
void main(){
    uv = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    gl_Position = vec4(uv, 0., 1.);
}
"""
_BACKDROP = """
#version 330
in vec2 uv;
out vec4 outColor;
uniform vec3 rightAxis, upAxis, eye, extents;
uniform vec2 frame, shift;
void main(){
    vec3 base = vec3(.085, .105, .137) + .068 * exp(-dot(uv,uv)*1.1) + .015*uv.y;
    if (eye.z > .02) {
        vec2 v = (uv-shift)*frame;
        vec3 p = rightAxis*v.x + upAxis*v.y;
        vec2 ground = p.xy - eye.xy * ((p.z + extents.z)/eye.z);
        vec2 q = ground/max(extents.xy, vec2(.15));
        float fade = smoothstep(.02,.2,eye.z);
        base *= 1. - .62*exp(-dot(q,q)*.8)*fade;
        vec2 cell = ground*4.;
        vec2 width = max(fwidth(cell), vec2(.0001));
        vec2 line = abs(fract(cell+.5)-.5)/width;
        float grid = 1.-smoothstep(.0,1.,min(line.x,line.y));
        base += grid*.043*fade*exp(-.38*dot(ground,ground))*(1.-smoothstep(.1,.45,max(width.x,width.y)));
    }
    outColor = vec4(base,1.);
}
"""
_VERTEX = """
#version 330
in vec3 position, normal, tint;
in vec2 texcoord;
out vec3 N, rgb;
out vec2 uv;
uniform mat4 mvp;
void main(){
    N = normal;
    rgb = tint;
    uv = vec2(texcoord.x, 1.-texcoord.y);
    gl_Position = mvp*vec4(position,1.);
}
"""
_SURFACE = """
#version 330
in vec3 N, rgb;
in vec2 uv;
out vec4 outColor;
uniform bool mapped, glass;
uniform sampler2D diffuse;
uniform vec3 eye;
void main(){
    vec3 n = dot(N,N) > .0001 ? normalize(N) : vec3(0.,0.,1.);
    if (dot(n,eye) < 0.) n = -n;
    // Lift dark paint in display space while keeping sampled maps in sRGB.
    vec3 base = pow(clamp(rgb,0.,1.), vec3(.68));
    if (mapped) base *= texture(diffuse,uv).rgb;
    if (glass) base = mix(base,vec3(.18,.31,.39),.72);
    vec3 light = normalize(vec3(-.6,.4,1.));
    float key = max(0.,dot(n,light));
    float fill = max(0.,dot(n,normalize(vec3(.8,-.4,.4))));
    float shine = pow(max(dot(n,normalize(light + eye)),0.),36.);
    float edge = pow(1.-clamp(dot(n,eye),0.,1.),3.);
    vec3 lit = base * (.58 + .32*key + .25*fill + .12*n.z);
    // Two softbox strips and a broad ceiling reflected by the clear finish.
    vec3 r = reflect(-eye,n);
    float strip = 1.-smoothstep(.015,.16,abs(r.z-.19));
    float bounce = 1.-smoothstep(.015,.11,abs(r.z+.37));
    float ceiling = smoothstep(.08,.72,r.z);
    float gloss = glass ? .9 : (mapped ? .23 : .69);
    vec3 studio = vec3(.73,.86,1.)*(strip*.42 + ceiling*.18)
                + vec3(1.,.92,.81)*bounce*.17;
    lit += gloss * (studio + shine*.48) + vec3(.74,.87,1.) * edge*.22;
    outColor = vec4(lit,glass ? .47 + edge*.45 : 1.);
}
"""


class Scene:
    def __init__(self, context):
        self.ctx = context
        self.back = context.program(vertex_shader=_BACKGROUND, fragment_shader=_BACKDROP)
        self.quad = context.vertex_array(self.back, [])
        self.surface = context.program(vertex_shader=_VERTEX, fragment_shader=_SURFACE)
        self.parts = []
        self.buffers = []
        self.maps = {}

    def load(self, model):
        for obj in reversed(self.buffers):
            obj.release()
        self.buffers.clear()
        self.parts.clear()
        for tex in self.maps.values():
            tex.release()
        self.maps.clear()
        if model:
            for mesh in sorted(model.meshes, key=lambda m: m.glass):
                if not mesh.faces.size:
                    continue
                vertices = self.ctx.buffer(mesh.vertices)
                self.buffers.append(vertices)
                indices = self.ctx.buffer(mesh.faces)
                self.buffers.append(indices)
                vao = self.ctx.vertex_array(self.surface, [
                    (vertices, '3f 3f 2f 3f', 'position', 'normal', 'texcoord', 'tint')
                ], indices)
                self.buffers.append(vao)
                self.parts.append((vao, mesh.diffuse, mesh.glass))

    def upload(self, key, rgba):
        h, w, _ = rgba.shape
        tex = self.ctx.texture((w, h), 4, rgba)
        if key in self.maps:
            self.maps[key].release()
        self.maps[key] = tex
        tex.build_mipmaps()

    def draw(self, camera, width, height, textured):
        ctx = self.ctx
        ctx.viewport = (0, 0, width, height)
        ctx.enable_only(0)
        ctx.fbo.depth_mask = True
        ctx.clear(.085, .105, .137, 1.)
        right, up, eye = camera.basis()
        self.back['rightAxis'].value = tuple(right)
        self.back['upAxis'].value = tuple(up)
        self.back['eye'].value = tuple(eye)
        self.back['frame'].value = tuple(camera.frame(width, height))
        self.back['shift'].value = tuple(camera.offset)
        self.back['extents'].value = tuple(camera.shape)
        self.quad.render(vertices=3)

        ctx.enable(gl.DEPTH_TEST)
        self.surface['mvp'].write(camera.matrix(width, height).T.astype('f4').tobytes())
        self.surface['eye'].value = tuple(eye)
        transparent = False
        for vao, key, glass in self.parts:
            if glass and not transparent:
                ctx.enable(gl.BLEND)
                ctx.blend_func = gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA, gl.ONE, gl.ONE_MINUS_SRC_ALPHA
                ctx.fbo.depth_mask = False
                transparent = True
            tex = self.maps.get(key) if textured else None
            self.surface['glass'].value = bool(glass)
            self.surface['mapped'].value = tex is not None
            if tex is not None:
                tex.use(0)
            vao.render()
        ctx.fbo.depth_mask = True
        ctx.enable_only(0)

    def release(self):
        self.load(None)
        self.quad.release()
        self.back.release()
        self.surface.release()


class Viewport(QOpenGLWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.model = self.scene = self.ctx = None
        self.camera = Camera(None)
        self.images = {}
        self.pending = set()
        self.dirty = False
        self.textured = True
        self.message = QLabel(self)
        self.message.setWordWrap(True)
        self.message.setAlignment(Qt.AlignCenter)
        self.message.hide()
        QVBoxLayout(self).addWidget(self.message)
        self.setCursor(Qt.OpenHandCursor)
        self.setToolTip("Drag to orbit · Right drag to pan · Wheel to zoom · Double-click to reset")

    def set_model(self, model: Model | None):
        self.model = model
        self.camera = Camera(model)
        self.images.clear()
        self.pending.clear()
        self.dirty = True
        if self.scene:
            self.message.hide()
        self.update()

    def set_texture(self, key: int, rgba: np.ndarray):
        if self.model and any(m.diffuse == key for m in self.model.meshes):
            self.images[key] = rgba
            self.pending.add(key)
            self.update()

    def set_textured(self, enabled: bool):
        self.textured = enabled
        self.update()

    def reset_view(self):
        self.camera.reset()
        self.update()

    def initializeGL(self):
        self.context().aboutToBeDestroyed.connect(self._cleanup)
        try:
            self.ctx = gl.create_context(require=330)
            self.scene = Scene(self.ctx)
            self.pending = set(self.images)
            self.dirty = True
            self.message.hide()
        except Exception as exc:
            self._error(f"OpenGL 3.3 preview unavailable. {exc}")

    def _error(self, text):
        self.message.setText(text[:450])
        self.message.show()

    def _cleanup(self):
        self.makeCurrent()
        if self.scene:
            self.scene.release()
            self.scene = None
        if self.ctx:
            self.ctx.release()
            self.ctx = None
        self.doneCurrent()

    def paintGL(self):
        if not self.scene or self.message.isVisible():
            return
        try:
            # Qt owns the target and replaces it on resize or DPI changes.
            self.ctx.detect_framebuffer(self.defaultFramebufferObject()).use()
            if self.dirty:
                self.scene.load(self.model)
                self.dirty = False
            while self.pending:
                key = self.pending.pop()
                self.scene.upload(key, self.images[key])
            dpr = self.devicePixelRatioF()
            self.scene.draw(self.camera, round(self.width()*dpr), round(self.height()*dpr), self.textured)
        except Exception as exc:
            self._error(f"Could not render this model. {exc}")

    def mousePressEvent(self, event):
        self.previous = event.position()
        self.setCursor(Qt.ClosedHandCursor)

    def mouseReleaseEvent(self, event):
        self.setCursor(Qt.OpenHandCursor)

    def mouseMoveEvent(self, event):
        delta = event.position() - getattr(self, 'previous', event.position())
        self.previous = event.position()
        if event.buttons() & Qt.LeftButton:
            self.camera.orbit(delta.x(), delta.y())
        elif event.buttons() & (Qt.RightButton | Qt.MiddleButton):
            self.camera.pan(delta.x(), delta.y(), self.width(), self.height())
        self.update()

    def mouseDoubleClickEvent(self, event):
        self.reset_view()

    def wheelEvent(self, event):
        self.camera.zoom(event.angleDelta().y()/120)
        self.update()
        event.accept()
