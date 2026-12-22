# RPF9 Explorer v0.2.1 component notices

These notes describe the sources and direct dependencies of the Windows build.
The [manifest](Cargo.toml) lists the selected features and the
[lockfile](Cargo.lock) records resolved dependencies.

## Reader and rendering

- The [v0.1.0 viewer](https://github.com/Nazzgy/RPF9-Explorer/tree/v0.1.0/explorer) is the historical reference for the user interface,
  camera, shaders, browsing and preview behaviour.
- The Rust resource, geometry, vehicle, texture and name readers adapt logic
  from [Blender Tools VI 0.12.3](https://github.com/Nazzgy/Blender-Tools-VI/tree/a5005068e1999f696f336c60f89865cf87609208/blender_tools_vi)
  by the Blender Tools VI contributors. The extension declares GPL-3.0-or-later.
  See the [GNU GPL version 3](licenses/GPL-3.0.txt).
- Archive access and name hashing use
  [vicerpf-core 0.9.8](https://github.com/0x000NULL/vicerpf/tree/b43b74923a27ec615fcd6872368759e9cb8145a6/core)
  by Ethan Aldrich ([MIT](licenses/vicerpf-core-MIT.txt)).
- The GFX10 S4K and D64K swizzles and array and snapshot layouts in
  [pixels.rs](src/images/pixels.rs) follow Blender Tools VI and
  [gta6x by HolyRoses](https://github.com/HolyRoses/gta6-explorer/tree/5f883c5046e72bae369210fd5745f2c777bde09f)
  ([MIT](licenses/bcpack/LICENSE-gta6x)).
- Texture decoding uses [bcpack-rs by Ahmet Dedeler](https://github.com/Ahmet-Dedeler/bcpack-rs/tree/95da8ca0e27cba836b1d87df919f654d7476692a)
  ([MIT](licenses/bcpack/LICENSE-MIT) or Apache-2.0). Its
  [third-party notices](licenses/bcpack/THIRD_PARTY_NOTICES.md) cover
  Microsoft silicon-rans, gta6x, [bcdec by Sergii Kudlai](licenses/bcpack/LICENSE-bcdec)
  and the source of the BC6H tables.

## Optional name dictionary

The [v0.2.1 vocabulary](https://github.com/Nazzgy/RPF9-Explorer/releases/download/v0.2.1/vocabulary.txt)
matches the [OpenRage name list](https://github.com/ragetools/openrage/blob/5f5c0d5dd4e38c6938434a289377b9694ededafc/assets/gta6_names/vocabulary.txt).
See the [OpenRage MIT notice](licenses/OpenRage-MIT.txt) and the
[upstream third-party credits](https://github.com/ragetools/openrage/blob/5f5c0d5dd4e38c6938434a289377b9694ededafc/LICENSE-third-party.md).
The name tables include contributions from reditec and the SparkIV contributors,
Midget (GTA6_NameLists), and the OpenVI-CE team (GTA6-StringsDatabase). The
upstream credits acknowledge i64_re for permission to use GTA6-StringsDatabase
in SparkIV. Other dictionaries may have different terms.

## Other direct dependencies

- [eframe and egui_glow 0.31.1](https://github.com/emilk/egui/tree/0.31.1)
  are available under the [MIT license](licenses/egui-MIT.txt) or Apache-2.0.
- The [collected MIT texts](licenses/direct-dependencies-MIT.txt) cover
  anyhow, bytemuck, flate2, glam, half, png, rfd, walkdir and windows-sys.
  Several of these crates offer alternative licenses.
