# RPF9 Explorer for Windows · Rust v0.3.0

This directory contains the Rust source for the [read-only viewer](../README.md).
The [portable Windows x64 EXE](https://github.com/Nazzgy/RPF9-Explorer/releases/download/v0.3.0/RPF9-Explorer-v0.3.0-win-x64.exe)
includes the name dictionary. Python, Blender and the Blender Tools VI
checkout are unnecessary for this build.

Archive editing, asset registration and the Import Wizard are later
[roadmap phases](../docs/shared-workflow.md#shared-roadmap). Opening an archive
or a game folder does not import assets or write changes to game files.

## Build and run

Use PowerShell in `native`. Install rustup, the Visual Studio C++ build tools
and a Windows SDK. The [toolchain file](rust-toolchain.toml) selects Rust
1.98.1. Use a graphics driver with desktop OpenGL 3.3 support.

For the same name coverage as the portable release, download
[`vocabulary.txt` from v0.3.0](https://github.com/Nazzgy/RPF9-Explorer/releases/download/v0.3.0/vocabulary.txt)
to a folder outside the repository. Set the path **before building**. This
example assumes the file is in Downloads.

```powershell
$env:RPF9_VOCABULARY = (Resolve-Path -LiteralPath "$HOME\Downloads\vocabulary.txt").Path
$expected = '45f6423bc93112212a6f5457875d2ae6d5fcc6bb1a81f1b3076251eef2687116'
if ((Get-FileHash -LiteralPath $env:RPF9_VOCABULARY -Algorithm SHA256).Hash -ne $expected) {
    throw 'Unexpected vocabulary file'
}
cargo run --release --locked
```

Cargo fetches dependencies on the first build. The build script compresses
the optional dictionary into the executable. Running the built viewer does
not need the text file. If you omit `RPF9_VOCABULARY`, the catalog still uses
built-in names and vehicle metadata. Unknown names appear as hexadecimal IDs.

For a build without launching the window, run `cargo build --release --locked`.
By default the executable is `target\release\rpf9-explorer.exe`. Run it directly
or pass a game directory or RPF file as its first argument. A detached archive
still requires access to the matching game installation and its texture stores.

## Check the viewer

Run the offline suite with `cargo test --release --locked`. The optional tests
use a compatible local installation, including the stock Picador and the
vehicle texture dictionary. Some expected counts are specific to build
1.0.2.1. The Windows rendering test requires OpenGL even when no window is
visible. The tandem axle test also needs a locally decoded Biff ZFT virtual
block. To run without that fixture, append `--skip tandem_export_mounts` to
the test command and omit the variable for that file.

```powershell
$env:RPF9_GAME = (Resolve-Path -LiteralPath (Read-Host 'Game folder')).Path
$env:RPF9_TEST_GAME = $env:RPF9_GAME
$env:RPF9_BIFF_VIRTUAL = (Resolve-Path -LiteralPath (Read-Host 'Biff virtual block')).Path
cargo test --release --locked -- --include-ignored
```

For authoring checks, the [loose pickup example](../README.md#check-a-loose-pickup-package)
reads a folder containing a complete nine-file package. Its synthetic tests run
in the offline suite without a local installation.

To check the executable independently, build it with the vocabulary, copy
the EXE to an empty folder outside the repository and run it from there.
The smoke check takes the game root and a **new output directory** outside
the game. Keep captures and other game-derived results private.

```powershell
$output = Join-Path $env:TEMP ("rpf9-check-" + [guid]::NewGuid())
.\rpf9-explorer.exe --smoke "$env:RPF9_GAME" "$output"
```

## Packaging a release

For a public Windows binary, remap the Cargo cache and checkout paths before
building. Rust diagnostics can include absolute paths even with debug symbols
stripped. Keep static CRT linking when setting compiler flags in the shell.

```powershell
$root = (Resolve-Path ..).Path
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-Ctarget-feature=+crt-static'
    "--remap-path-prefix=$env:USERPROFILE=/rust-user"
    "--remap-path-prefix=$root=/rpf9-explorer"
    "--remap-path-prefix=$($env:USERPROFILE.Replace('\','/'))=/rust-user"
    "--remap-path-prefix=$($root.Replace('\','/'))=/rpf9-explorer"
) -join [char]31
cargo build --release --locked
```

Verify that the EXE contains no local paths and run the standalone check above
with the exact executable to upload. For the v0.3.0 dictionary, the report
should show `names=1008789` with the EXE alone in its folder.

See the [acceptance checks](SPEC.md) and [component notices](NOTICES.md).
Texture decoding uses [bcpack-rs by Ahmet Dedeler](https://github.com/Ahmet-Dedeler/bcpack-rs/tree/95da8ca0e27cba836b1d87df919f654d7476692a).
