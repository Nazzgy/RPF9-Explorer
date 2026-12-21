"""Exercise the actual Qt paint path without presenting a window."""
import unittest
import numpy as np
from PySide6.QtCore import QPointF
from PySide6.QtWidgets import QApplication
from explorer.picture import Picture, thumbnail, to_image


class Pictures(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.app = QApplication.instance() or QApplication(["pictures", "-platform", "offscreen"])

    def setUp(self):
        self.pixels = np.zeros((8, 16, 4), dtype=np.uint8)
        self.pixels[:4, :, 0] = 255
        self.pixels[4:, :, 2] = 255
        self.widget = Picture()
        self.widget.resize(160, 160)
        self.widget.set_image(self.pixels)

    def test_packed_channels_checker_and_clear(self):
        self.pixels.fill(0)
        rgb = self.widget.grab().toImage()
        self.assertEqual(rgb.pixelColor(80, 60).name(), "#ff0000")
        self.assertEqual(rgb.pixelColor(80, 100).name(), "#0000ff")
        self.assertEqual(rgb.pixelColor(80, 35).name(), "#161b23")
        self.widget.set_alpha(True)
        grid = self.widget.grab().toImage()
        self.assertEqual(len({grid.pixel(x, 60) for x in range(50, 100)}), 2)
        self.widget.set_image(None)
        self.assertEqual(self.widget.grab().toImage().pixelColor(80, 80).name(), "#161b23")

    def test_thumbnail_and_copy(self):
        image = to_image(self.pixels)
        icon = thumbnail(self.pixels).toImage()
        self.pixels.fill(0)
        self.assertEqual(image.pixelColor(4, 1).getRgb(), (255, 0, 0, 0))
        self.assertEqual((icon.width(), icon.height()), (48, 48))
        self.assertEqual(icon.pixelColor(24, 16).name(), "#ff0000")
        self.assertEqual(icon.pixelColor(24, 31).name(), "#0000ff")
        self.assertEqual(icon.pixelColor(24, 5).name(), "#161b23")

    def test_zoom_anchor_and_fit(self):
        self.widget.actual()
        self.assertAlmostEqual(self.widget._target().width(), 16)
        p = QPointF(85, 78)
        old = self.widget._target()
        self.widget._zoom(p, 3)
        new = self.widget._target()
        self.assertGreater(new.width(), old.width())
        self.assertAlmostEqual((p.x()-old.x())/old.width(), (p.x()-new.x())/new.width())
        self.assertAlmostEqual((p.y()-old.y())/old.height(), (p.y()-new.y())/new.height())
        self.widget.fit()
        self.widget.resize(320, 100)
        target = self.widget._target()
        self.assertEqual(target.center(), QPointF(160, 50))
        self.assertEqual(target.width(), 2 * target.height())
        self.assertLess(target.height(), 100)
