"""Regression tests for the Z-up camera and a headless OpenGL render."""
import unittest
import numpy as np
from explorer.types import Mesh, Model
from explorer.viewport import Camera, Scene


def sample():
    xyz = [[12, 72, -3], [14, 72, -3], [14, 74, -3], [12, 74, -3]]
    data = np.array([p + [0, 0, 1] + uv + [1, 1, 1]
                     for p, uv in zip(xyz, [[0, 0], [1, 0], [1, 1], [0, 1]])], 'f4')
    return Model([Mesh(data, np.array([[0, 1, 2], [2, 3, 0]], 'u4'), 10)], [])


class Preview(unittest.TestCase):
    def test_fit_and_reset(self):
        model = sample()
        camera = Camera(model)
        vertices = model.meshes[0].vertices[:, :3]
        for width, height in ((800, 600), (200, 900), (0, 0)):
            original = camera.matrix(width, height)
            clip = original @ np.c_[vertices, np.ones(4)].T
            self.assertTrue(np.all(np.abs(clip[:3]) < 1))
            self.assertAlmostEqual(np.max(np.abs(clip[:2])), .84)
            camera.orbit(75, 12)
            camera.zoom(3)
            camera.pan(25, -10, width, height)
            camera.reset()
            np.testing.assert_allclose(camera.matrix(width, height), original)

    def test_orbit_preserves_pixels_per_unit_before_and_after_zoom(self):
        model = sample()
        model.meshes[0].vertices[:, 1] *= 4
        camera = Camera(model)
        for size in ((736, 428), (320, 740)):
            # The silhouette changes with angle. Measure projection scale instead.
            def pixels_per_unit():
                axes = camera.matrix(*size)[:2, :3]
                return np.linalg.norm(axes, axis=1) * np.array(size) / 2

            camera.reset()
            initial = pixels_per_unit()[0]
            for steps in (0, 2):
                camera.zoom(steps)
                for dx, dy in ((125, 0), (0, 90), (-212, -160), (350, 60)):
                    camera.orbit(dx, dy)
                    np.testing.assert_allclose(pixels_per_unit(), initial * 1.16**steps)

    def test_pan_by_screen_pixels(self):
        camera = Camera(sample())
        camera.zoom(2)
        camera.pan(42, -23, 400, 900)
        camera.orbit(90, 12)
        point = camera.matrix(400, 900) @ np.array([13, 73, -3, 1])
        np.testing.assert_allclose(point[:2], [42/200, 23/450], atol=1e-5)

    def test_camera_limits(self):
        camera = Camera(None)
        camera.orbit(70, 1e5)
        for delta in (1e5, -1e5):
            camera.zoom(delta)
            self.assertTrue(np.isfinite(camera.matrix(0, 200)).all())

    def test_render_uv_and_clear(self):
        import moderngl
        try:
            ctx = moderngl.create_standalone_context(require=330)
        except Exception as exc:
            self.skipTest(f"No standalone GL context: {exc}")
        with ctx:
            fbo = ctx.simple_framebuffer((128, 128))
            fbo.use()
            scene = Scene(ctx)
            model = sample()
            camera = Camera(model)
            camera.yaw = 0
            camera.pitch = np.pi/2
            scene.load(model)
            image = np.zeros((16, 16, 4), dtype='u1')
            image[:8, :, 0] = 255
            image[8:, :, 2] = 255
            image[:, :, 3] = 255
            scene.upload(10, image)
            scene.draw(camera, 128, 128, True)
            pixels = np.frombuffer(fbo.read(), 'u1').reshape(128, 128, 3)
            self.assertGreater(int(pixels[85, 64, 0]) - int(pixels[85, 64, 2]), 60)
            self.assertGreater(int(pixels[42, 64, 2]) - int(pixels[42, 64, 0]), 60)
            # A dark paint swatch should still catch studio light.
            model.meshes[0].vertices[:, 8:] = .07
            scene.load(model)
            scene.draw(camera, 128, 128, False)
            self.assertGreater(min(fbo.read(viewport=(64, 64, 1, 1))), 55)
            scene.load(None)
            scene.draw(Camera(None), 128, 128, True)
            self.assertLess(max(fbo.read(viewport=(64, 64, 1, 1))), 75)
            scene.release()
            fbo.release()
        ctx.release()
