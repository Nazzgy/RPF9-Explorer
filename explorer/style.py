"""Shared icon set and palette for the browser and the executable."""
from functools import lru_cache

from PySide6.QtCore import Qt, QSize
from PySide6.QtGui import QIcon, QPainter, QPixmap
from PySide6.QtSvg import QSvgRenderer
from PySide6.QtWidgets import QPushButton

GLYPHS = {
    "logo": '<rect width="24" height="24" rx="6" fill="#58e2c2" stroke="none"/><path stroke="#102b2b" stroke-width="1.8" d="M5 8l7-3.5L19 8l-7 3.5zM5 12l7 3.5 7-3.5M5 16l7 3.5 7-3.5"/>',
    "folder": '<path d="M2 7V5q0-1 1-1h6l2 2h9q2 0 2 2v10q0 2-2 2H4q-2 0-2-2zM2 9h20"/>',
    "rpf": '<path d="M4 5l8-3 8 3v14l-8 3-8-3zM4 5l8 3 8-3M12 8v14M8 3.5l8 3V11"/>',
    "model": '<path d="M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5M12 12v10"/>',
    "picture": '<rect x="3" y="3" width="18" height="18" rx="3"/><circle cx="8" cy="8" r="1.5"/><path d="M3 18l6-5 3 2 5-6 4 5"/>',
    "file": '<path d="M5 2h9l5 5v15H5zM14 2v6h5M9 12h6M9 16h6"/>',
    "back": '<path d="M19 12H5l6-6m-6 6 6 6"/>',
    "forward": '<path d="M5 12h14l-6-6m6 6-6 6"/>',
    "up": '<path d="M12 19V5l-6 6m6-6 6 6"/>',
    "find": '<circle cx="10.5" cy="10.5" r="6.8"/><path d="M16 16l5 5"/>',
    "reset": '<path d="M4 9a8 8 0 1 1 0 6M4 4v5h5"/>',
    "lock": '<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 1 1 8 0v3M12 14v3"/>',
    "fit": '<path d="M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"/>',
    "library": '<path d="M3 4v16M8 4v16M13 4v16M17 4l4 16"/>',
    "warning": '<path d="M12 3 2 20h20zM12 9v4m0 3v.2"/>',
}

COLOURS = {"rpf": "#74dcc7", "folder": "#e6bb72", "picture": "#b29afe",
           "model": "#75b5ff", "warning": "#ffb589"}


@lru_cache(maxsize=96)
def icon(key, colour="", size=48):
    if key in ("zft", "zdd", "zdr"):
        key = "model"
    if key in ("ztd", "ttpf", "stores"):
        key = "picture"
    stroke = colour or COLOURS.get(key, "#a9b5c5")
    body = GLYPHS.get(key, GLYPHS["file"])
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"'
           f' stroke="{stroke}" stroke-linejoin="round" stroke-linecap="round"'
           f' stroke-width="1.65">{body}</svg>')
    pix = QPixmap(size, size)
    pix.fill(Qt.transparent)
    painter = QPainter(pix)
    QSvgRenderer(svg.encode()).render(painter)
    painter.end()
    return QIcon(pix)


def button(text, fn, glyph="", style="", tip=""):
    widget = QPushButton(text)
    widget.setCursor(Qt.PointingHandCursor)
    widget.setObjectName(style)
    if glyph:
        widget.setIcon(icon(glyph, "#143330" if style == "primary" else ""))
        widget.setIconSize(QSize(18, 18))
    if tip:
        widget.setToolTip(tip)
    widget.clicked.connect(lambda: fn())
    return widget


THEME = """
* {font-family: "Segoe UI"; font-size: 13px; color: #e4e9f1; outline: 0;}
QMainWindow, QDialog, QWidget#page {background: #10141a;}
QFrame#pane, QWidget#pane, QFrame#card {background: #181e26;}
QFrame#card {border: 1px solid #303a45; border-radius: 14px;}
QFrame#top, QFrame#strip {background: #181e26; border-bottom: 1px solid #303741;}
QFrame#address {background: #10151b; border: 1px solid #333c47; border-radius: 6px;}
QFrame#foot {background: #181e26; border-top: 1px solid #303741;}
QLabel {background: transparent;}
QLabel#brand {font-size: 17px; font-weight: 650;}
QLabel#title {font-size: 28px; font-weight: 650;}
QLabel#head {font-size: 14px; font-weight: 600;}
QLabel#small {font-size: 12px; color: #9cabbc;}
QLabel#section {font-size: 11px; font-weight: 650; color: #9cabbc; letter-spacing: 1px;}
QLabel#accent {font-size: 12px; color: #74dcc7; font-weight: 600;}
QPushButton, QSpinBox {background: #232c37; border: 1px solid #36414e; padding: 6px 11px; border-radius: 6px; font-weight: 500;}
QPushButton:hover, QPushButton#flat:hover {background: #303c4b; border-color: #445160;}
QPushButton:pressed {background: #17212a;}
QPushButton:disabled {color: #677586;}
QPushButton#primary {background: #63dec2; color: #112925; border-color: #63dec2; font-weight: 650;}
QPushButton#primary:hover {background: #86ead4;}
QPushButton#flat {border: 1px solid transparent; background: transparent; padding: 4px; color: #cad3de;}
QPushButton#flat:checked, QPushButton:checked {background: #183c39; color: #78ebd1; border-color: #2f635d;}
QLineEdit {background: #10151b; border: 1px solid #333c47; border-radius: 6px; padding: 6px 9px; selection-background-color: #23594f;}
QLineEdit:focus, QPushButton:focus {border-color: #58b6a2;}
QTableView, QListView, QTreeWidget {background: #151a21; border: none; selection-background-color: #20433f; selection-color: #dbfff8;}
QTreeWidget {background: #181e26;}
QTreeWidget::item {height: 31px; padding-right: 4px;}
QTableView::item {padding: 0 5px;}
QTableView::item:hover, QTreeWidget::item:hover, QListView::item:hover {background: #232e39;}
QTableView::item:selected, QTreeWidget::item:selected, QListView::item:selected {background: #20433f; color: #defff8;}
QListView::item {padding: 3px; border-radius: 6px; font-size: 12px;}
QHeaderView, QHeaderView::section, QTableCornerButton::section {background: #1b222c; color: #aab8ca; border: none; font-size: 12px;}
QHeaderView::section {padding: 6px; border-bottom: 1px solid #303741; text-align: left;}
QSplitter::handle {background: #2b333d;}
QSplitter::handle:hover {background: #4a9286;}
QScrollBar {background: #151a21; border: 0; width: 12px; height: 12px; margin: 0;}
QScrollBar::handle {background: #3a4655; border-radius: 4px; margin: 2px; min-height: 28px; min-width: 28px;}
QScrollBar::handle:hover {background: #526579;}
QScrollBar::add-line, QScrollBar::sub-line {height: 0; width: 0;}
QScrollBar::add-page, QScrollBar::sub-page {background: none;}
QToolTip {color: #ecf1f7; background: #28313d; padding: 5px; border: 1px solid #485667;}
"""
