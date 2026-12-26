# RPF9 Explorer

Browse GTA VI RPF9 archives on Windows, rotate 3D models and open their linked
textures without launching the game or extracting files to disk.

**[Download the portable Rust EXE for Windows x64](https://github.com/Nazzgy/RPF9-Explorer/releases/download/v0.3.0/RPF9-Explorer-v0.3.0-win-x64.exe)** · [v0.3.0 release notes](https://github.com/Nazzgy/RPF9-Explorer/releases/tag/v0.3.0)

**Download only the EXE to run the viewer.** It contains the full
`vocabulary.txt` dictionary with 1,008,789 name candidates. The separate
dictionary download is optional for building from source.

You need a compatible GTA VI installation and OpenGL 3.3 for 3D previews.

![RPF9 Explorer showing the Picador 3D model and its linked textures inside a nested vehicle archive](docs/screenshots/model-preview.png)

## What changed in 0.3.0

The Rust source includes a [loose pickup checker](#check-a-loose-pickup-package)
for authors preparing a vehicle before registration. It checks all four levels
of detail and flags inconsistent wheel attachments, collision groups and body
deformation bindings. The portable viewer retains its read-only workflow.
See the [changelog](CHANGELOG.md).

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

## Raptor Police

The [Raptor export guide](https://github.com/Nazzgy/Blender-Tools-VI/blob/main/docs/vehicle-addon.md) covers the three ZFTs produced by Blender Tools VI
and the remaining VISE registration work. The loose pickup checker below expects
a different package layout.

## Roadmap

The planned [Handling Editor](docs/shared-workflow.md#explorer-modules) will let
you edit vehicle handling and review which vehicles share a record. The current
viewer cannot save handling changes.

The Asset Validator, manual import of loose assets and the optional Import Wizard
remain planned. Dropping an archive or folder into the current viewer opens it for browsing.

[How RPF9 Explorer and Blender Tools VI work together](docs/shared-workflow.md) covers the planned drag-and-drop workflow, World Editor and Animation Editor.

## Open files

Run `RPF9-Explorer-v0.3.0-win-x64.exe` directly. The Rust viewer runs without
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

The `check_vehicle` Cargo example checks the experimental four-wheel pickup
layout. It requires the [Rust build tools](native/README.md#build-and-run)
and a source checkout. The portable viewer has no command or menu for this check.
Run it from `native/` with the folder containing all nine resources and the
vehicle ID.

```powershell
cargo run --release --locked --example check_vehicle -- "D:\Vehicles\addon" fordraptor
```

Blender's three ZFTs cover High, Mid, Low and Base. The checker also requires
two batch ZDRs and four ZMTs for appearance, handling, hull and interior bounds.
It checks IDs, geometry slots, texture ownership, skeletons, physics arrays
and handling entries. For the supported single-body deformation grid it
checks the parent chain and the first joint's cell binding.

**Development builds after 0.3.0** also check the body solver, the Base
render map and matching drawable identifiers across the three ZFTs. For
authored passive hoods and tailgates, the checker verifies the paired
regions, parent bindings and hinge markers. Other multi-body layouts
remain outside these checks.

The development checker also lists raw collision material IDs by ZFT
and primitive type. A set of boxes with only ID zero deserves a closer
look when investigating missing impact effects. Zero can be valid on
helper shapes. Triangle-based bounds store their materials separately.

For vehicle window tables, the development checker reports the number of
shatter maps per fragment and checks the record spans, encoded rows, glass
materials and geometry links. Missing maps remain valid for older exports.
The checker does not simulate projectile impacts.

The command reports triangle counts and handling modes. Invalid data and
`INCOMPLETE` diagnostics produce a nonzero exit code. A successful check leaves
driving behaviour, damage and registration in the shared game tables unverified.
The command never opens or changes a game archive.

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
