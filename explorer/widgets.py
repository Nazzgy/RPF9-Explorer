from concurrent.futures import ThreadPoolExecutor
from PySide6.QtCore import Qt, QObject, Signal, Slot, QAbstractTableModel, QModelIndex
from PySide6.QtWidgets import (QFrame, QHBoxLayout, QLabel, QLineEdit, QSizePolicy,
                               QVBoxLayout)
from .catalog import human_size
from .style import icon


class Jobs(QObject):
    """Serialize reader access and suppress results for selections left behind."""
    done = Signal(object, object)

    def __init__(self):
        super().__init__()
        self.worker = ThreadPoolExecutor(max_workers=1, thread_name_prefix="RPF")
        self.tasks = {}
        self.done.connect(self.finish, Qt.QueuedConnection)

    def cancel(self, *channels):
        for channel in channels:
            previous = self.tasks.pop(channel, None)
            if previous:
                previous[0].cancel()

    def submit(self, channel, fn, ok, error):
        self.cancel(channel)
        task = self.worker.submit(fn)
        self.tasks[channel] = (task, ok, error)
        task.add_done_callback(lambda future: self.done.emit(channel, future))

    @Slot(object, object)
    def finish(self, channel, future):
        current = self.tasks.get(channel)
        if current is None or current[0] is not future:
            return
        _, ok, error = self.tasks.pop(channel)
        try:
            result = future.result()
        except Exception as exc:
            error(str(exc) or type(exc).__name__)
        else:
            ok(result)

    def close(self):
        self.cancel(*list(self.tasks))
        self.worker.shutdown(wait=False, cancel_futures=True)


def box(parent=None, vertical=False, padding=(0, 0, 0, 0), spacing=0):
    layout = QVBoxLayout(parent) if vertical else QHBoxLayout(parent)
    layout.setContentsMargins(*padding)
    layout.setSpacing(spacing)
    return layout


def bar(name="strip", padding=(14, 9, 14, 9), spacing=8, vertical=False):
    frame = QFrame(objectName=name)
    return frame, box(frame, vertical, padding, spacing)


def label(text="", name="", variable=False):
    widget = QLabel(text, objectName=name)
    widget.setTextFormat(Qt.PlainText)
    if variable:
        widget.setSizePolicy(QSizePolicy.Ignored, QSizePolicy.Preferred)
        widget.setMinimumWidth(0)
    return widget


def badge(key, size=20):
    widget = label()
    widget.setPixmap(icon(key, "", max(48, size * 2)).pixmap(size, size))
    return widget


def search(placeholder):
    edit = QLineEdit(placeholderText=placeholder)
    edit.setClearButtonEnabled(True)
    edit.addAction(icon("find"), QLineEdit.LeadingPosition)
    return edit


class Files(QAbstractTableModel):
    HEADERS = ("Name", "Type", "Size")

    def __init__(self):
        super().__init__()
        self.rows = []
        self.column = 0
        self.descending = False

    def rowCount(self, parent=QModelIndex()):
        return 0 if parent.isValid() else len(self.rows)

    def columnCount(self, parent=QModelIndex()):
        return len(self.HEADERS)

    def headerData(self, section, orientation, role):
        if role == Qt.DisplayRole and orientation == Qt.Horizontal:
            return self.HEADERS[section]

    def data(self, index, role):
        if not index.isValid():
            return
        row = self.rows[index.row()]
        col = index.column()
        if role == Qt.DisplayRole:
            if col == 0:
                return row.name
            if col == 1:
                return row.type_label
            return human_size(row.size) if row.kind != "folder" else ""
        if role == Qt.TextAlignmentRole and col == 2:
            return Qt.AlignRight | Qt.AlignVCenter
        if role == Qt.DecorationRole and col == 0:
            return icon(row.kind if row.kind in ("folder", "ztd", "ttpf", "rpf", "zft", "zdr", "zdd") else "file")
        if role == Qt.ToolTipRole:
            return "\n".join(filter(None, (row.name, row.type_label, row.key)))

    def sort(self, column, order):
        self.column = max(0, column)
        self.descending = order == Qt.DescendingOrder
        self.set_rows(self.rows)

    def set_rows(self, rows):
        def key(row):
            name = row.name.casefold()
            if self.column == 1:
                return row.type_parts, name
            return (row.size, name) if self.column == 2 else name
        self.beginResetModel()
        self.rows = sorted(rows, key=key, reverse=self.descending)
        self.rows.sort(key=lambda r: r.kind != "folder")
        self.endResetModel()
