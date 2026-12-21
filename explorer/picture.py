"""Pan and zoom a texture, including RGB data hidden by a packed alpha channel."""
from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QBrush, QColor, QImage, QPainter, QPixmap
from PySide6.QtWidgets import QWidget

BACKGROUND = QColor("#161b23")


def to_image(rgba):
    h, w, _ = rgba.shape
    return QImage(rgba.data, w, h, w * 4, QImage.Format_RGBA8888).copy()


def thumbnail(rgba, size=48):
    image = to_image(rgba).convertToFormat(QImage.Format_RGBX8888)
    result = QPixmap(size, size)
    result.fill(BACKGROUND)
    small = image.scaled(size, size, Qt.KeepAspectRatio, Qt.SmoothTransformation)
    with QPainter(result) as painter:
        painter.drawImage((size - small.width()) // 2, (size - small.height()) // 2, small)
    return result


def _checker():
    tile = QPixmap(20, 20)
    tile.fill(QColor("#303844"))
    with QPainter(tile) as painter:
        for i in (0, 10):
            painter.fillRect(i, i, 10, 10, QColor("#424b58"))
    return QBrush(tile)


class Picture(QWidget):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.setAttribute(Qt.WA_OpaquePaintEvent)
        self._checker = _checker()
        self._alpha = False
        self.set_image(None)

    def set_image(self, rgba):
        self._image = QImage() if rgba is None else to_image(rgba)
        self._opaque = None
        self._drag = None
        self.setCursor(Qt.ArrowCursor if rgba is None else Qt.OpenHandCursor)
        self.fit()

    def set_alpha(self, enabled):
        self._alpha = enabled
        self.update()

    def fit(self):
        self._scale = None
        self._offset = QPointF()
        self.update()

    def actual(self):
        self._scale = 1.0
        self._offset = QPointF()
        self.update()

    def _target(self):
        if self._image.isNull():
            return QRectF()
        w, h = self._image.width(), self._image.height()
        scale = self._scale or min(max(1, self.width()-24) / w, max(1, self.height()-24) / h)
        rect = QRectF(0, 0, w * scale, h * scale)
        rect.moveCenter(QRectF(self.rect()).center() + self._offset)
        return rect

    def _zoom(self, point, steps):
        rect = self._target()
        if rect.isEmpty():
            return
        scale = rect.width() / self._image.width()
        self._scale = min(8192., max(.0001, scale * 1.2 ** max(-40, min(40, steps))))
        self._offset += (point - rect.center()) * (1 - self._scale / scale)
        self.update()

    def wheelEvent(self, event):
        self._zoom(event.position(), event.angleDelta().y() / 120)
        event.accept()

    def mousePressEvent(self, event):
        if not self._image.isNull() and event.button() in (Qt.LeftButton, Qt.MiddleButton):
            self._drag = event.position()
            self.setCursor(Qt.ClosedHandCursor)

    def mouseMoveEvent(self, event):
        if self._drag is not None:
            self._offset += event.position() - self._drag
            self._drag = event.position()
            self.update()

    def mouseReleaseEvent(self, event):
        if self._drag is not None:
            self._drag = None
            self.setCursor(Qt.OpenHandCursor)

    def mouseDoubleClickEvent(self, event):
        self.fit()

    def paintEvent(self, event):
        with QPainter(self) as painter:
            painter.fillRect(self.rect(), BACKGROUND)
            if self._image.isNull():
                return
            rect = self._target()
            painter.setRenderHint(QPainter.SmoothPixmapTransform, rect.width() < self._image.width())
            if self._alpha:
                painter.fillRect(rect.intersected(QRectF(self.rect())), self._checker)
                painter.drawImage(rect, self._image)
            else:
                if self._opaque is None:
                    self._opaque = self._image.convertToFormat(QImage.Format_RGBX8888)
                painter.drawImage(rect, self._opaque)
