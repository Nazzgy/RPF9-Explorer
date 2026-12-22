# Changelog

## [0.2.1](https://github.com/Nazzgy/RPF9-Explorer/releases/tag/v0.2.1) · 2026-12-22

- Show numbered middle axles and inner wheels on dual-tyre vehicles. Ignore steering and drive helpers when placing wheels.
- Check the collision primitive before using its dimensions. Accept narrow tyre discs such as those on the BMX.
- Add regression tests for wheel names and the ten wheel mounts of a three-axle Biff.
- Retire the Python viewer and its build tooling. The historical source remains available under [v0.1.0](https://github.com/Nazzgy/RPF9-Explorer/tree/v0.1.0).

The Windows viewer remains read-only. See [known limitations](README.md#known-limitations) for archive editing, preview fidelity and missing dependencies.

## [0.2.0](https://github.com/Nazzgy/RPF9-Explorer/releases/tag/v0.2.0)

- Released the standalone Rust viewer for Windows x64 with nested archive browsing, 3D previews, texture inspection and a bundled name dictionary.
