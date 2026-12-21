# RPF9 Explorer v1

A portable Windows executable browses an existing GTA VI installation or opens an
individual RPF9 file read-only. Source data stays in place. A separate compatible
game root supplies the existing reader and shared texture stores for a detached
archive. Embedded archives open by exact record identity. Display paths can
contain slashes and unresolved names remain searchable as 16-digit hex keys.

Users can navigate back, filter a folder, inspect a ZTD texture dictionary or
TTPF store, and orbit and zoom a supported ZFT, ZDR or ZDD mesh. The 3D view
uses available colour maps. Each texture referenced by a model is selectable,
including missing links, without losing the model. The preview is an inspection
of the resource, not a simulation of game shaders or a full vehicle assembly.

Checks cover navigation, reference identity, preview decoding, unavailable data,
selection changes, and a real installation smoke test when available. No game
assets, local paths or game binaries are inputs to the application build.
