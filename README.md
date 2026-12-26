# RPF9 Explorer

Browse GTA VI RPF9 archives on Windows, rotate 3D models and open their linked
textures without launching the game or extracting files to disk.

**[Download the portable Rust EXE for Windows x64](https://github.com/Nazzgy/RPF9-Explorer/releases/download/v0.2.1/RPF9-Explorer-v0.2.1-win-x64.exe)** · [v0.2.1 release notes](https://github.com/Nazzgy/RPF9-Explorer/releases/tag/v0.2.1)

**Download only the EXE to run the viewer.** It contains the full
`vocabulary.txt` dictionary with 1,008,789 name candidates. The separate
dictionary download is optional for building from source.

You need a compatible GTA VI installation and OpenGL 3.3 for 3D previews.

![RPF9 Explorer showing the Picador 3D model and its linked textures inside a nested vehicle archive](docs/screenshots/model-preview.png)

## What changed in 0.2.1

Vehicle previews now recognise numbered middle axles, inner wheels on dual-tyre
assemblies and narrow bicycle tyres. See the [changelog](CHANGELOG.md).

## Known limitations

- **Read-only archives.** You can browse and preview files. Creating archives,
  adding, replacing or deleting entries, saving changes and reopening edited
  archives remain planned.
- **Vehicle previews.** Wheel placement uses available metadata for the first
  configuration. Missing external rims, tyres or texture references can leave a
  preview incomplete. The viewer does not simulate suspension, collisions or damage.
- **Rendering.** Native paint, decals, glass and lighting can look different in game.
  Some meshes and texture layouts are unsupported. A successful preview does not
  guarantee a working in-game vehicle.

## Roadmap

The Asset Validator, manual import of loose assets and the optional Import Wizard
remain planned. Dropping an archive or folder into the current viewer opens it for browsing.

[How RPF9 Explorer and Blender Tools VI work together](docs/shared-workflow.md) covers the planned drag-and-drop workflow, World Editor and Animation Editor.

## Open files

Run `RPF9-Explorer-v0.2.1-win-x64.exe` directly. The Rust viewer runs without
Python, Blender or a separate Blender Tools VI checkout.

* Choose **Open game folder** (Ctrl+Shift+O) and select the directory containing
  the original `game_*_master.exe` and the RPF files. The reader opens the game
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
* To find the model shown above, open `levels.rpf`, filter for `vehicles_cars_pickup`,
  double-click the matching archive and filter for `picador_hi.zft`.
  Unresolved names are shown as hexadecimal identifiers.

## Inspect assets

Select a ZFT, ZDR or compatible ZDD to preview its primary geometry. Drag to
orbit, right-drag to pan, scroll to zoom, double-click to reset. **Textures**
switches colour maps on and off. Click a thumbnail to view a referenced texture
and **Model** to return to the same camera. The gallery filters on texture names,
material roles and source IDs. Hover for full identifiers and lookup errors.

![A linked texture showing the Picador dashboard gauges and indicator lights, with the Model button for returning to the 3D view](docs/screenshots/linked-texture.png)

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

## Check a loose pickup package

The development branch includes a read-only command for the experimental
four-wheel pickup layout. Run it from `native/` with the folder containing
the nine resources and the vehicle ID.

```powershell
cargo run --release --locked --example check_vehicle -- "D:\Vehicles\addon" fordraptor
```

The checker reads three ZFTs, both batch ZDRs and the four ZMTs for appearance,
handling, hull and interior bounds. It checks IDs, hierarchy, geometry slots,
typed metadata and handling map entries. It reports missing files and incomplete
bindings. A successful check does not validate driving behaviour or registration
in the shared game tables. The command never opens or changes a game archive.

## Source and build

The [Rust project](native/) contains the viewer and its tests. From the
repository root, use PowerShell on Windows x64 with rustup and the Visual
Studio C++ build tools installed.

```powershell
Set-Location native
cargo test --release --locked
cargo build --release --locked
```

The executable is `native/target/release/rpf9-explorer.exe`. To include the
same dictionary as the portable release, follow the [build guide](native/README.md)
before running Cargo. Without the dictionary, the viewer uses built-in names
and vehicle metadata.

See the [acceptance checks](native/SPEC.md) and [component notices](native/NOTICES.md).
Texture decoding uses [bcpack-rs by Ahmet Dedeler](https://github.com/Ahmet-Dedeler/bcpack-rs).
