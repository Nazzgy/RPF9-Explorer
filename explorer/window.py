from functools import partial
from pathlib import Path
from PySide6.QtCore import Qt, QSize
from PySide6.QtGui import QShortcut
from PySide6.QtWidgets import (QAbstractItemView, QFileDialog, QFrame, QHeaderView,
                               QMainWindow, QSplitter, QStackedWidget, QTableView,
                               QTreeWidget, QTreeWidgetItem, QWidget)

from .catalog import Catalog, STORE_ROOT, find_game, open_archive
from .preview import Inspector
from .style import button, icon
from .widgets import Files, Jobs, badge, bar, box, label, search


class Window(QMainWindow):
    def __init__(self, names=None, cache=None):
        super().__init__()
        self.setWindowTitle("RPF9 Explorer")
        self.setWindowIcon(icon("logo", "", 128))
        self.setAcceptDrops(True)
        self.resize(1440, 860)
        self.setMinimumSize(980, 600)
        self.jobs = Jobs()
        self.catalog = self.listing = None
        self.names, self.cache = names, cache
        self.history = []
        self.position = -1
        self.pages = QStackedWidget()
        self.setCentralWidget(self.pages)
        self.pages.addWidget(self._welcome())
        self.pages.addWidget(self._browser())
        self.shortcuts = []
        for keys, handler in (("Ctrl+O", self.choose_file), ("Ctrl+Shift+O", self.choose_folder),
                              ("Alt+Left", self.backward.click), ("Alt+Right", self.forward.click),
                              ("Alt+Up", self.up.click), ("Ctrl+F", self.query.setFocus),
                              ("Backspace", self.up.click)):
            self.shortcuts.append(QShortcut(keys, self, activated=handler))
        self._nav_state()

    def _welcome(self):
        page = QWidget(objectName="page")
        layout = box(page, True)
        layout.addStretch()
        card, column = bar("card", (44, 38, 44, 38), 14, True)
        card.setFixedWidth(530)
        column.addWidget(badge("logo", 54), 0, Qt.AlignCenter)
        column.addWidget(label("RPF9 Explorer", "title"), 0, Qt.AlignCenter)
        column.addWidget(label("Browse GTA VI archives, 3D models and textures.", "small"), 0, Qt.AlignCenter)
        column.addSpacing(12)
        buttons = box(spacing=10)
        for text, action, glyph, style in (
            ("Open game folder", self.choose_folder, "folder", "primary"),
            ("Open RPF file", self.choose_file, "rpf", "")):
            item = button(text, action, glyph, style)
            item.setFixedHeight(43)
            buttons.addWidget(item)
        column.addLayout(buttons)
        self.welcome_text = label("Or drop a folder or an RPF9 archive here", "small")
        self.welcome_text.setWordWrap(True)
        self.welcome_text.setAlignment(Qt.AlignCenter)
        column.addWidget(self.welcome_text)
        layout.addWidget(card, 0, Qt.AlignCenter)
        layout.addSpacing(22)
        layout.addWidget(label("Read-only   ·   Local files only", "small"), 0, Qt.AlignCenter)
        layout.addStretch()
        return page

    def _browser(self):
        page = QWidget(objectName="page")
        layout = box(page, True)
        title, line = bar("top", (18, 12, 16, 12), 10)
        line.addWidget(badge("logo", 28))
        line.addWidget(label("RPF9 Explorer", "brand"))
        line.addStretch()
        line.addWidget(badge("lock", 15))
        line.addWidget(label("Read-only", "small"))
        line.addSpacing(10)
        line.addWidget(button("Open RPF", self.choose_file, "rpf", "", "Open archive  ·  Ctrl+O"))
        line.addWidget(button("Game folder", self.choose_folder, "folder", "primary", "Open folder  ·  Ctrl+Shift+O"))
        layout.addWidget(title)
        nav, line = bar("strip", (12, 8, 14, 8), 5)
        self.backward = button("", lambda: self.go(-1), "back", "flat", "Back  ·  Alt+Left")
        self.forward = button("", lambda: self.go(1), "forward", "flat", "Forward  ·  Alt+Right")
        self.up = button("", self.parent_folder, "up", "flat", "Up  ·  Alt+Up")
        for b in self.backward, self.forward, self.up:
            line.addWidget(b)
        address, self.crumbs = bar("address", (5, 1, 5, 1), 2)
        line.addWidget(address, 1)
        self.query = search("Filter name or hash")
        self.query.setToolTip("Filter this folder and its subfolders  ·  Ctrl+F")
        self.query.setMaximumWidth(360)
        self.query.setMinimumWidth(230)
        self.query.textChanged.connect(self._filter)
        line.addWidget(self.query, 0)
        layout.addWidget(nav)

        split = QSplitter()
        split.setHandleWidth(2)
        split.setChildrenCollapsible(False)
        side, column = bar("pane", vertical=True, padding=(0, 0, 0, 0), spacing=0)
        side.setMinimumWidth(145)
        head, row = bar()
        row.addWidget(label("LIBRARY", "section"))
        column.addWidget(head)
        self.tree = QTreeWidget(headerHidden=True)
        self.tree.setUniformRowHeights(True)
        self.tree.setIndentation(15)
        self.tree.setIconSize(QSize(17, 17))
        self.tree.setHorizontalScrollBarPolicy(Qt.ScrollBarAlwaysOff)
        self.tree.setTextElideMode(Qt.ElideMiddle)
        self.tree.itemClicked.connect(self._jump)
        self.tree.itemActivated.connect(self._jump)
        column.addWidget(self.tree, 1)
        split.addWidget(side)

        self.files = Files()
        self.table = QTableView()
        self.table.setModel(self.files)
        self.table.setMinimumWidth(300)
        self.table.setIconSize(QSize(18, 18))
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.SingleSelection)
        self.table.setEditTriggers(QAbstractItemView.NoEditTriggers)
        self.table.setVerticalScrollMode(QAbstractItemView.ScrollPerPixel)
        self.table.setShowGrid(False)
        self.table.verticalHeader().hide()
        self.table.verticalHeader().setDefaultSectionSize(32)
        self.table.setWordWrap(False)
        self.table.setTextElideMode(Qt.ElideMiddle)
        header = self.table.horizontalHeader()
        header.setDefaultAlignment(Qt.AlignLeft | Qt.AlignVCenter)
        header.setSectionResizeMode(0, QHeaderView.Stretch)
        header.resizeSection(1, self.table.fontMetrics().horizontalAdvance(".zbdd - Ray tracing") + 32)
        header.resizeSection(2, 96)
        header.setMinimumHeight(36)
        self.table.sortByColumn(0, Qt.AscendingOrder)
        self.table.setSortingEnabled(True)
        self.table.selectionModel().currentRowChanged.connect(self._selected)
        self.table.activated.connect(self.activate)
        split.addWidget(self.table)

        self.inspector = Inspector(self.jobs)
        self.inspector.setMinimumWidth(380)
        split.addWidget(self.inspector)
        split.setSizes([225, 490, 725])
        split.setStretchFactor(0, 0)
        split.setStretchFactor(1, 1)
        split.setStretchFactor(2, 1)
        layout.addWidget(split, 1)
        foot, line = bar("foot", (15, 7, 15, 7), 12)
        self.total = label("", "accent")
        self.status = label("", "small", True)
        self.info = label("", "small")
        line.addWidget(self.total)
        line.addWidget(self.status, 1)
        line.addWidget(self.info)
        layout.addWidget(foot)
        return page

    def dragEnterEvent(self, event):
        urls = event.mimeData().urls()
        if len(urls) == 1 and urls[0].isLocalFile():
            event.acceptProposedAction()

    def dropEvent(self, event):
        self.load(Path(event.mimeData().urls()[0].toLocalFile()))
        event.acceptProposedAction()

    def choose_folder(self):
        path = QFileDialog.getExistingDirectory(self, "Select the GTA VI installation folder")
        if path:
            self.load(Path(path))

    def choose_file(self):
        path = QFileDialog.getOpenFileName(self, "Open RPF9 archive", "", "RPF archives (*.rpf)")[0]
        if path:
            self.load(Path(path))

    def _note(self, text):
        self.welcome_text.setText(text[:320])
        self.status.setText(text)
        self.status.setToolTip(text)

    def _failed(self, reason):
        self._note("Could not open item. " + reason)
        self._nav_state()

    def load(self, source):
        source = source.resolve()
        if not source.exists():
            return self._failed("The selected path does not exist.")
        if source.is_file():
            try:
                open_archive(source)
            except (OSError, ValueError) as exc:
                return self._failed(str(exc))
        root = find_game(source, self.catalog.root if self.catalog else None)
        if not root and source.is_file():
            path = QFileDialog.getExistingDirectory(self, "Select the matching GTA VI root for this archive")
            if not path:
                return self._note("A matching game folder is required to read this archive.")
            root = find_game(Path(path))
        if not root:
            return self._failed("Choose the game folder containing game_*_master.exe.")
        self._note("Opening " + source.name + "…")
        self.inspector.clear("Opening…")
        self.jobs.submit("navigation", lambda: Catalog.open(source, root, self.names, self.cache),
                         self._opened, self._failed)

    def _opened(self, result):
        self.catalog, listing = result
        self.history.clear()
        self.position = -1
        self.tree.clear()
        self.nodes = {}
        self._node((), "Archives", "library")
        self._node((STORE_ROOT,), "Texture stores", "picture")
        self._branches(self.catalog.listing(()))
        count = len(self.catalog.archives)
        self.info.setText(f"{count} archive{'s' if count != 1 else ''}   ·   {len(self.catalog.lib.vocabulary):,} names")
        self.setWindowTitle(f"{self.catalog.archives[0].name if listing.location else self.catalog.root.name}  |  RPF9 Explorer")
        self.pages.setCurrentIndex(1)
        self._display(listing)

    def _node(self, path, title, kind):
        if path in self.nodes:
            return self.nodes[path]
        parent = self.tree if path in ((), (STORE_ROOT,)) else self.nodes[path[:-1]]
        node = QTreeWidgetItem(parent, [title])
        node.setIcon(0, icon(kind))
        node.setToolTip(0, title)
        node.setData(0, Qt.UserRole, path)
        self.nodes[path] = node
        return node

    def _branches(self, listing):
        path = listing.location
        for i, part in enumerate(path, 1):
            self._node(path[:i], part.label, part.kind)
        children = sorted((r for r in listing.items if r.container), key=lambda r: r.name.casefold())
        if len(children) <= 150:
            for part in children:
                self._node(path + (part,), part.label, part.kind)
        self.nodes[path].setExpanded(True)

    def _jump(self, node):
        path = node.data(0, Qt.UserRole)
        if self.listing and path != self.listing.location:
            self.navigate(path)

    def _nav_state(self):
        self.backward.setEnabled(self.position > 0)
        self.forward.setEnabled(self.position + 1 < len(self.history))
        self.up.setEnabled(bool(self.listing and self.listing.location))

    def go(self, delta):
        index = self.position + delta
        if 0 <= index < len(self.history):
            self.navigate(self.history[index], index)

    def parent_folder(self):
        if self.listing and self.listing.location:
            self.navigate(self.listing.location[:-1])

    def navigate(self, path, index=None):
        catalog = self.catalog
        self._note("Reading directory…")
        self.inspector.clear()
        self.jobs.submit("navigation", lambda: catalog.listing(path),
                         lambda result: self._display(result, index), self._failed)

    def _display(self, listing, index=None):
        path = listing.location
        self.listing = listing
        if index is None:
            del self.history[self.position + 1:]
            self.history.append(path)
            index = len(self.history) - 1
        self.position = index
        self._nav_state()
        self._branches(listing)
        self.tree.setCurrentItem(self.nodes[path])
        self.tree.scrollToItem(self.nodes[path])
        self.query.blockSignals(True)
        self.query.clear()
        self.query.blockSignals(False)
        self._filter("")
        self._breadcrumbs(path)
        self._note(self.catalog.notice or str(self.catalog.root))

    def _breadcrumbs(self, path):
        while self.crumbs.count():
            widget = self.crumbs.takeAt(0).widget()
            if widget:
                widget.deleteLater()
        self.crumbs.addWidget(button("Archives", lambda: self.navigate(()), "library", "flat"))
        for i, part in enumerate(path, 1):
            if i < len(path) - 2:
                if i == 1:
                    self.crumbs.addWidget(label("…", "small"))
                continue
            self.crumbs.addWidget(label("›", "small"))
            name = part.label
            short = name if len(name) <= 30 else name[:13] + "…" + name[-14:]
            crumb = button(short, partial(self.navigate, path[:i]), "", "flat", part.name)
            crumb.setMinimumWidth(0)
            crumb.setMaximumWidth(220)
            self.crumbs.addWidget(crumb)
        self.crumbs.addStretch()

    def _filter(self, value):
        if self.listing:
            self.inspector.clear()
            self.files.set_rows(self.listing.filter(value))
            self.table.scrollToTop()
            n = len(self.files.rows)
            self.total.setText(f"{n:,} item" + ("" if n == 1 else "s"))
            self._note("No matching entries in this archive." if not n and value else str(self.catalog.root))

    def _selected(self, index):
        if index.isValid():
            item = self.files.rows[index.row()]
            self._note("    ".join(filter(None, (item.key, item.name))))
            self.inspector.select(self.catalog, item)

    def activate(self, index):
        if index.isValid():
            item = self.files.rows[index.row()]
            if item.container:
                self.navigate(self.listing.location + (item,))

    def closeEvent(self, event):
        self.inspector.clear()
        self.jobs.close()
        super().closeEvent(event)
