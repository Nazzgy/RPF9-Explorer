"""Regression tests for the preview adapter, independent of the game."""
import struct
import unittest
from unittest.mock import Mock, patch

import numpy as np
from blender_tools_vi.geometry import Resource

from explorer.model import _mounts, _instance, decode_model
from explorer.types import Mesh


class ModelTests(unittest.TestCase):
    def test_wheels_use_vehicle_part_colour_instead_of_sampling_packed_layer_as_rgb(self):
        from explorer.model import LAYER, LAYER_DIFFUSE, _wheels
        from explorer.types import Model
        car = Mock(wheels={"tyre": 33}, radius=.31)
        car.wheel.return_value = ("tyre", (bytes(256), 128))
        body = Mock()
        body.skeleton.return_value = [("wheel_lf", -1, (-1, 0, 0), (0, 0, 0, 1), (1, 1, 1))]
        body.wheel_bounds.return_value = {"wheel_lf": (0.1, 0.3)}
        colours = np.zeros((3, 4), dtype="u1")
        colours[:, 3] = 35
        palette = np.zeros((256, 3), dtype="f4")
        palette[35] = (.25, .24, .24)
        result, links = Model([], []), {}
        with patch("explorer.model.Resource") as reader:
            wheel = reader.return_value
            wheel.drawables.return_value = iter([16])
            wheel.shaders.return_value = [(0x99AD6FC9, {LAYER: 100, LAYER_DIFFUSE: 101})]
            wheel.parts.return_value = [(0, (np.eye(3), np.array([[0, 1, 2]]),
                                             {24: colours, 28: np.zeros((3, 2))}))]
            _wheels(result, links, body, 0, car, "_hi", palette)
        self.assertIsNone(result.meshes[0].diffuse)
        np.testing.assert_allclose(result.meshes[0].vertices[:, 8:], palette[[35]*3])
        self.assertEqual(set(links), {100, 101})

    def test_missing_wheel_preserves_body_and_its_links(self):
        car = Mock(parts=[], wheels={"tyre": 123})
        car.wheel.side_effect = KeyError("missing")
        with patch("explorer.model.Resource") as reader, patch(
                "explorer.model._recipe", return_value=(car, "_hi")):
            model = reader.return_value
            model.drawables.return_value = [0]
            model.shaders.return_value = [(1, {0xC8E8C282: 100})]
            model.parts.return_value = [(0, (np.eye(3), np.array([[0, 1, 2]]), {}))]
            model.skeleton.return_value = [
                ("wheel_lf", -1, (-1, 0, 0), (0, 0, 0, 1), (1, 1, 1))]
            model.wheel_bounds.return_value = {"wheel_lf": (0.1, 0.3)}
            result = decode_model(bytes(256), 128, "car_hi.zft")
        car.wheel.assert_called_once_with("tyre", "_hi")
        self.assertEqual(len(result.meshes), 1)
        self.assertEqual([link.key for link in result.textures], [100])
        self.assertIn("tyre", result.warnings[0])

    def test_wheel_mounts_require_known_bones_and_apply_parent_transform(self):
        half = np.sqrt(.5)
        bones = [
            ("body", -1, (1, 0, 0), (0, 0, half, half), (2, 1, 1)),
            ("wheel_lf", 0, (1, 0, 0), (0, 0, 0, 1), (1, 1, 1)),
            ("wheel_turn_rf", 0, (0, 0, 1), (0, 0, 0, 1), (1, 1, 1)),
        ]
        mounts = _mounts(bones)
        self.assertEqual(list(mounts), ["wheel_lf"])
        np.testing.assert_allclose(mounts["wheel_lf"], [1, 2, 0])

    def test_right_wheel_rotates_and_uses_inverse_normal_scale(self):
        vertices = np.ones((1, 11), dtype=np.float32)
        part = Mesh(vertices, np.zeros((1, 3), dtype=np.uint32), 42)
        result = _instance(part, np.array([3, 0, 0]), 1, 2)
        np.testing.assert_allclose(result.vertices[0, :3], [2, -2, 2])
        np.testing.assert_allclose(result.vertices[0, 3:6], np.array([-2, -1, 1]) / np.sqrt(6))
        np.testing.assert_array_equal(vertices, 1)
        self.assertEqual(result.diffuse, 42)

    def test_drawable_local_shaders_and_unresolved_references(self):
        points = np.eye(3, dtype=np.float32)
        faces = np.array([[0, 1, 2]], dtype=np.int32)
        uv = points[:, :2].copy()
        with patch("explorer.model.Resource") as reader:
            model = reader.return_value
            model.drawables.return_value = [0, 16]
            model.shaders.side_effect = [
                [(1, {0xC8E8C282: 123, 0x1E77BF4C: 456})],
                [(2, {0xC8E8C282: 789, 0xCAB: 456})],
            ]
            model.parts.return_value = [(0, (points, faces, {28: uv}))]
            result = decode_model(bytes(256), 128, "example.zdd", None, None)
        self.assertEqual([m.diffuse for m in result.meshes], [123, 789])
        links = {link.key: link.roles for link in result.textures}
        self.assertEqual(set(links), {123, 456, 789})
        self.assertEqual(len(result.textures), 3)
        self.assertEqual(len(links[456]), 2)
        mesh = result.meshes[0]
        self.assertEqual(mesh.vertices.dtype, np.float32)
        self.assertEqual(mesh.faces.dtype, np.uint32)
        self.assertTrue(mesh.vertices.flags.c_contiguous)
        np.testing.assert_array_equal(mesh.vertices[:, 6:8], uv)
        np.testing.assert_array_equal(mesh.vertices[:, 8:], 1)
        np.testing.assert_allclose(np.linalg.norm(mesh.vertices[:, 3:6], axis=1), 1)

    def test_invalid_virtual_and_missing_drawables(self):
        for size in (0, 257, 128):
            with self.assertRaises(ValueError):
                decode_model(bytes(256), size, "bad.zft", None, None)

    def test_byte_skin_indices_in_sibling_reader(self):
        # Resource.mesh masks even 8-bit skin indices with 4095. NumPy 2
        # rejects the operation, so verify the dependency pin with a real VB.
        data = bytearray(1024)
        struct.pack_into("<Q", data, 8, 0x50000080)
        struct.pack_into("<Q", data, 128 + 24, 0x60000000)
        struct.pack_into("<Q", data, 128 + 64, 0x50000100)
        data[256 + 208] = 12
        data[256 + 208 + 20] = 4
        struct.pack_into("<I", data, 256 + 4 * 20, 36)
        data[768 + 36] = 239
        resource = Resource(data, 768)
        with patch.object(resource, "faces", return_value=np.array([[0, 1, 2]])):
            _, _, channels = resource.mesh(0)
        self.assertEqual(channels[20][0, 0], 239)
