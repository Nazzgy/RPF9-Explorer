# RPF9 Explorer

A read-only Windows desktop browser for GTA VI RPF9 archives. It opens the local
files in place and keeps previews in memory. It does not launch a game, change
archives or extract game assets to disk.

## Open files

Run **RPF9 Explorer.exe** on Windows x64. The one-file build includes Python,
Qt, NumPy and the reader. It unpacks its runtime into a temporary directory
at startup. A graphics driver supporting OpenGL 3.3 is required for 3D.

* Choose **Open game folder** (Ctrl+Shift+O) and select the directory containing
  the original game_*_master.exe and the RPF files. The reader opens the game
  executable as data. File layouts are build-specific.
* Choose **Open RPF file** (Ctrl+O) to browse one archive. If it is outside
  the installation, open the matching game folder first or select it when
  prompted. For another installation, switch game folders before opening a
  detached archive. Model materials can depend on that installation's files.
* Dropping a folder or archive onto the window and passing a path as the
  first command-line argument are also supported.
* Double-click folders and archives to open them. Use Alt+Left, Alt+Right,
  Alt+Up or the path bar to navigate. Click a column heading to sort. Ctrl+F
  filters names and hexadecimal identifiers within the current folder and its
  virtual subfolders. Open a nested archive to search its contents.
* With the local vocabulary, try **levels.rpf**, filter for **vehicles_cars_pickup**,
  double-click the matching archive and filter for **picador_hi.zft**.
  Unresolved names are shown as hexadecimal identifiers.

## Inspect assets

Select a ZFT, ZDR or compatible ZDD to preview its primary geometry. Drag to
orbit, right-drag to pan, scroll to zoom, double-click to reset. **Textures**
switches colour maps on and off. Click a thumbnail to view a referenced texture
and **Model** to return to the same camera. The gallery filters on texture names,
material roles and source IDs. Hover for full identifiers and lookup errors.

Select a ZTD for embedded images. **Texture stores** in the sidebar opens the
installation's TTPF collections. Click a thumbnail, drag to pan, scroll to zoom,
use **1:1** for preview pixels or double-click to fit. **Alpha** toggles the
checkerboard. Some maps store data in the alpha channel. Use the layer control
for supported arrays. Large textures use smaller mips, with a 4096-pixel
preview limit. Only visible thumbnails and model colour maps are requested.

The renderer approximates game materials. It uses direct colour maps, vertex
normals and available vehicle palette data. Verified vehicle metadata can add
the first configuration's rims and tyres at the rest-pose wheel locations.
Packed surface maps are available for inspection. Masks, dynamic shaders,
animation and world composition are outside this viewer's scope. Some model
layouts, volume and cube textures, and missing external links cannot be
previewed. An unavailable link remains in the list. Unsupported files stay
browsable. Resource reads are limited to 512 MiB and large meshes have
additional geometry limits.

## Source and build

Use Python 3.12 x64 on Windows. Set BLENDER_TOOLS_VI to the checkout of
Blender Tools VI with its 0.11.0 Python modules, or keep it in the sibling
directory named **Blender Tools VI**. The build uses the current reader sources.
Blender is not needed. Keep NumPy at 1.26.4 because the reader uses integer
masking on narrow vertex channels.

~~~powershell
py -3.12 -m venv .venv
.venv\Scripts\python.exe -m pip install -r requirements.txt
.venv\Scripts\python.exe -B launch.py
.venv\Scripts\python.exe -B build.py
~~~

The build runs the offline tests before packaging. Use an unused output folder
with **--out** for another build. Supply **--vocabulary PATH** to include a
local vocabulary.txt and its precomputed lookup index in a private executable.
For source runs set RPF9_VOCABULARY to the path to the text file. Without a
dictionary the reader uses its built-in names and vehicle metadata only.

If Windows temporarily denies access during the manifest update, wait for the
file lock to clear and run the build again. Intermediate executables in the
build directory can be incomplete. Only use the published file in the output
directory after a successful build.

~~~powershell
$env:PYTHONPATH = (Resolve-Path '..\Blender Tools VI').Path
.venv\Scripts\python.exe -B -m unittest discover -s tests -v
~~~

An optional hidden integration check targets a compatible installation with
Picador, the graphics store, vehicle_common.ztd and a matching vocabulary.
Pass **--smoke GAME_ROOT NEW_OUTPUT_FOLDER** to launch.py or the executable.
The output must be a new directory outside the game. It contains a JSON report
and private screenshots from the actual application.

The BCPack decoder from Blender Tools VI adapts
[bcpack-rs by Ahmet Dedeler](https://github.com/Ahmet-Dedeler/bcpack-rs).
See [component notices](NOTICES.md) and [scope](SPEC.md).

### Reader compatibility

The [Blender Tools VI checkout at 73fc794](https://github.com/Nazzgy/Blender-Tools-VI/tree/73fc794b56970dbaaa6a14ea990542d170007684)
lacks `blender_tools_vi/vocabulary.py`. The module is required even if you
skip the optional vocabulary text file. Check for it before starting the app.

All 28 offline tests passed with the Python modules from the 0.11.0 extension
ZIP. If you have this package, unpack its contents into a directory named
`blender_tools_vi` and set `BLENDER_TOOLS_VI` and `PYTHONPATH` to its parent.
The build script also expects the Blender Tools VI `LICENSE` in that parent
directory. The portable executable already includes the reader.
