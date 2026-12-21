"""Model and texture inspector with on-demand thumbnails."""
from collections import OrderedDict, deque

from PySide6.QtCore import QAbstractListModel, QModelIndex, QRect, QSize, Qt, QTimer
from PySide6.QtGui import QColor, QIcon
from PySide6.QtWidgets import (QFrame, QListView, QSpinBox, QStackedWidget,
                               QSplitter, QStyle, QStyledItemDelegate, QWidget)

from .catalog import MODELS, PICTURES, human_size
from .picture import Picture, thumbnail
from .style import icon, button
from .types import Model
from .viewport import Viewport
from .widgets import bar, box, label, search


class Tile(QStyledItemDelegate):
    """Keep the texture role and ID on separate lines, even at high DPI."""
    def sizeHint(self, option, index):
        return QSize(140, 111)

    def paint(self, painter, option, index):
        painter.save()
        area = option.rect.adjusted(2, 2, -2, -2)
        if option.state & QStyle.State_Selected:
            painter.fillRect(area, QColor("#20433f"))
        elif option.state & QStyle.State_MouseOver:
            painter.fillRect(area, QColor("#232e39"))
        pic = index.data(Qt.DecorationRole)
        pic.paint(painter, QRect(area.center().x() - 31, area.top() + 4, 62, 62))
        lines = index.data(Qt.DisplayRole).splitlines()
        font = option.font
        font.setPixelSize(12)
        painter.setFont(font)
        for i, line in enumerate(lines[:2]):
            painter.setPen(QColor("#9cabbc" if i else "#e4e9f1"))
            rect = QRect(area.x() + 3, area.y() + 68 + 16 * i, area.width() - 6, 17)
            text = painter.fontMetrics().elidedText(line, Qt.ElideMiddle, rect.width())
            painter.drawText(rect, Qt.AlignCenter, text)
        painter.restore()


class Links(QAbstractListModel):
    def __init__(self, request):
        super().__init__()
        self.request = request
        self.all = []
        self.rows = []
        self.icons = OrderedDict()
        self.errors = {}

    def rowCount(self, parent=QModelIndex()):
        return 0 if parent.isValid() else len(self.rows)

    def data(self, index, role):
        if not index.isValid():
            return
        texture = self.rows[index.row()]
        key = texture.key
        if role == Qt.DecorationRole:
            if key in self.errors:
                return icon("warning")
            if key not in self.icons:
                self.request(key)
                return icon("picture")
            self.icons.move_to_end(key)
            return self.icons[key]
        if role == Qt.DisplayRole:
            role = next((r for r in texture.roles if not r.startswith("0x")), "")
            name = texture.name or role or (texture.roles[0] if texture.roles else f"{key:016x}")
            return name if not texture.roles else f"{name}\n{key:016x}"
        if role == Qt.ToolTipRole:
            return "\n".join(filter(None, (texture.name, f"{key:016x}", ", ".join(texture.roles),
                                            self.errors.get(key))))

    def update_image(self, key, image=None, error=None):
        if error:
            self.errors[key] = error
        else:
            self.icons[key] = QIcon(thumbnail(image.rgba, 68))
            if len(self.icons) > 400:
                self.icons.popitem(last=False)
        row = self.indices.get(key)
        if row is not None:
            ix = self.index(row)
            self.dataChanged.emit(ix, ix, [Qt.DecorationRole])

    def set_links(self, links):
        self.all = links
        self.icons.clear()
        self.errors.clear()
        self.filter("")

    def filter(self, text):
        text = text.strip().lower()
        self.beginResetModel()
        self.rows = [t for t in self.all if text in t.name.lower() or text in f"{t.key:016x}"
                     or any(text in role.lower() for role in t.roles)] if text else self.all
        self.indices = {t.key: i for i, t in enumerate(self.rows)}
        self.endResetModel()


class Inspector(QFrame):
    def __init__(self, jobs):
        super().__init__(objectName="pane")
        self.jobs = jobs
        self.deferred = QTimer(self, singleShot=True)
        self.deferred.timeout.connect(self._next_thumbnail)
        layout = box(self, True)
        title, line = bar()
        self.kind = label("", "accent")
        self.name = label("", "head", True)
        self.size = label("", "small")
        line.addWidget(self.kind)
        line.addWidget(self.name, 1)
        line.addWidget(self.size)
        layout.addWidget(title)

        splitter = QSplitter(Qt.Vertical)
        splitter.setHandleWidth(3)
        splitter.setChildrenCollapsible(False)
        layout.addWidget(splitter, 1)
        top = QWidget()
        top.setMinimumHeight(190)
        splitter.addWidget(top)
        view = box(top, True)
        self.pages = QStackedWidget()
        self.message = label("", "small")
        self.message.setWordWrap(True)
        self.message.setAlignment(Qt.AlignCenter)
        self.message.setMargin(24)
        self.message.setMinimumSize(0, 0)
        self.viewport = Viewport()
        self.picture = Picture()
        for widget in (self.message, self.viewport, self.picture):
            self.pages.addWidget(widget)
        view.addWidget(self.pages, 1)

        self.controls, line = bar(padding=(10, 7, 10, 7), spacing=6)
        self.back = button("Model", self.show_model, "back", "flat")
        self.mapped = button("Textures", lambda: None, "", "flat")
        self.mapped.setCheckable(True)
        self.mapped.setChecked(True)
        self.mapped.toggled.connect(self.viewport.set_textured)
        self.reset = button("", self.viewport.reset_view, "reset", "flat", "Reset camera")
        self.fit = button("", self.picture.fit, "fit", "flat", "Fit texture")
        self.actual = button("1:1", self.picture.actual, "", "flat", "One pixel per preview pixel")
        self.alpha = button("Alpha", lambda: None, "", "flat", "Show transparency")
        self.alpha.setCheckable(True)
        self.alpha.toggled.connect(self.picture.set_alpha)
        self.layer = QSpinBox()
        self.layer.setPrefix("Layer ")
        self.layer.setMinimum(1)
        self.layer.valueChanged.connect(self._load_layer)
        self.details = label("", "small", True)
        for widget in (self.back, self.details, self.layer, self.alpha, self.actual, self.fit, self.mapped, self.reset):
            line.addWidget(widget, int(widget is self.details))
        view.addWidget(self.controls)

        self.bottom = QFrame(objectName="pane")
        self.bottom.setMinimumHeight(140)
        splitter.addWidget(self.bottom)
        lower = box(self.bottom, True)
        header, line = bar()
        self.count = label("", "head")
        self.query = search("Filter textures")
        self.query.setMinimumWidth(85)
        self.query.setMaximumWidth(240)
        line.addWidget(self.count)
        line.addStretch()
        line.addWidget(self.query)
        lower.addWidget(header)
        self.grid = QListView()
        self.grid.setViewMode(QListView.IconMode)
        self.grid.setMovement(QListView.Static)
        self.grid.setResizeMode(QListView.Adjust)
        self.grid.setUniformItemSizes(True)
        self.grid.setWordWrap(False)
        self.grid.setItemDelegate(Tile(self.grid))
        self.grid.setGridSize(QSize(142, 113))
        self.grid.setIconSize(QSize(60, 60))
        self.grid.setTextElideMode(Qt.ElideMiddle)
        self.grid.setVerticalScrollMode(QListView.ScrollPerPixel)
        self.grid.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.links = Links(self._request)
        self.grid.setModel(self.links)
        self.grid.selectionModel().currentChanged.connect(self._picked)
        self.query.textChanged.connect(self._filter)
        lower.addWidget(self.grid)
        splitter.setSizes([515, 255])
        splitter.setStretchFactor(0, 1)
        splitter.setStretchFactor(1, 0)
        self.clear()

    def clear(self, message="Select a model or texture dictionary to preview it here."):
        self.jobs.cancel("preview", "thumb", "layer")
        self.deferred.stop()
        self.model = self.item = self.texture = None
        self.pending = OrderedDict()
        self.maps = deque()
        self.busy_key = None
        self.links.set_links([])
        self.query.clear()
        self.bottom.hide()
        self.controls.hide()
        self.name.setText("Preview")
        self.name.setToolTip("")
        self.kind.clear()
        self.size.clear()
        self.viewport.set_model(None)
        self.picture.set_image(None)
        self._message(message)

    def _message(self, text):
        self.message.setText(text[:450])
        self.pages.setCurrentWidget(self.message)

    def select(self, catalog, item):
        self.clear()
        self.catalog = catalog
        self.item = item
        self.name.setText(item.label)
        self.name.setToolTip(item.name + "\n" + item.key)
        self.kind.setText(item.type_label)
        self.size.setText(human_size(item.size) if item.kind != "folder" else "")
        if item.kind in MODELS | PICTURES:
            self._message("Reading preview…")
            self.jobs.submit("preview", lambda: catalog.preview(item), self._ready,
                             lambda text: self._message("Preview unavailable\n\n" + text))
        elif item.container:
            self._message("Double-click to browse this " + ("archive." if item.kind == "rpf" else "folder."))
        else:
            self._message(f"No visual preview for this file type.\n\n{item.key}")

    def _ready(self, data):
        if isinstance(data, Model):
            self.model = data
            self.viewport.set_model(data)
            self.show_model()
            mapped = {m.diffuse for m in data.meshes}
            textures = sorted(data.textures, key=lambda x: (x.key not in mapped,
                              all(role.startswith("0x") for role in x.roles)))
            # Keep GPU and staging memory bounded even for scenes with many materials.
            keys = dict.fromkeys(m.diffuse for m in data.meshes if m.diffuse is not None)
            limit = 1024 if len(keys) <= 16 else 512 if len(keys) <= 64 else 256
            self.maps = deque((key, limit) for key in list(keys)[:256])
        else:
            textures = data
        self.links.set_links(textures)
        if textures:
            self.bottom.show()
            self._filter("")
            if not self.model:
                self.grid.setCurrentIndex(self.links.index(0))
            self.deferred.start(0)
        elif not self.model:
            self._message("This dictionary is empty.")

    def _filter(self, text):
        self.pending.clear()
        self.links.filter(text)
        title = "Linked textures" if self.model else "Textures"
        self.count.setText(f"{title}  ·  {len(self.links.rows):,}")

    def _mode(self, model):
        self.controls.show()
        self.back.setVisible(not model and self.model is not None)
        for w in self.mapped, self.reset:
            w.setVisible(model)
        for w in self.alpha, self.fit, self.actual:
            w.setVisible(not model)
        self.layer.hide()

    def show_model(self):
        if not self.model:
            return
        self.jobs.cancel("layer")
        self.texture = None
        self.grid.setCurrentIndex(QModelIndex())
        self.pages.setCurrentWidget(self.viewport)
        self._mode(True)
        triangles = sum(len(mesh.faces) for mesh in self.model.meshes)
        issues = self.model.warnings
        info = f"{triangles:,} triangles" + ("  ·  Partial" if issues else "")
        self.details.setText(info)
        self.details.setToolTip("\n".join(issues) or "Drag to rotate, right drag to pan, scroll to zoom")

    def _picked(self, index):
        if not index.isValid():
            return
        self.texture = self.links.rows[index.row()]
        self._mode(False)
        self.layer.blockSignals(True)
        self.layer.setValue(1)
        self.layer.blockSignals(False)
        self._load_layer(1)

    def _load_layer(self, value):
        if self.texture is None:
            return
        key = self.texture.key
        catalog = self.catalog
        self.details.setText(self.texture.name or f"{key:016x}")
        self._message("Decoding texture…")
        self.jobs.submit("layer", lambda: catalog.images.read(key, 4096, value - 1),
                         self._image, lambda text: self._message("Texture unavailable\n\n" + text))

    def _image(self, data):
        self.picture.set_image(data.rgba)
        self.pages.setCurrentWidget(self.picture)
        self.layer.blockSignals(True)
        self.layer.setMaximum(data.layers)
        self.layer.blockSignals(False)
        self.layer.setVisible(data.layers > 1)
        title = self.texture.name or f"{self.texture.key:016x}"
        info = f"{data.width} × {data.height}  ·  {data.format}"
        h, w = data.rgba.shape[:2]
        if (w, h) != (data.width, data.height):
            info += f"  ·  {w} × {h} preview"
        self.details.setText(info + "   ·   " + title)
        self.details.setToolTip("\n".join((title, info, data.source, *self.texture.roles)))
        self.links.update_image(self.texture.key, data)

    def _request(self, key):
        if key != self.busy_key:
            self.pending[key] = None
            if len(self.pending) > 90:
                self.pending.popitem(last=False)
            if self.busy_key is None and not self.deferred.isActive():
                self.deferred.start(0)

    def _next_thumbnail(self):
        if self.busy_key is not None:
            return
        mapped = bool(self.maps)
        if mapped:
            key, limit = self.maps.popleft()
            self.pending.pop(key, None)
        elif self.pending:
            key, _ = self.pending.popitem(last=False)
            limit = 128
        else:
            return
        self.busy_key = key
        catalog = self.catalog

        def finish(data=None, error=None):
            if mapped and data:
                self.viewport.set_texture(key, data.rgba)
            self.links.update_image(key, data, error)
            self.busy_key = None
            self.deferred.start(0)

        self.jobs.submit("thumb", lambda: catalog.images.read(key, limit), finish,
                         lambda text: finish(error=text))
