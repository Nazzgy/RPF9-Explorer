# Native Explorer acceptance checks

Phase 1 retains the Windows viewer's read-only workflow. No Blender checkout,
Python runtime, game process, network service or installed add-on is needed
to run it. Test all file operations on an existing installation opened for
reading. Keep game data, vocabulary, local paths and captures out of Git.

- Open a game root or an individual archive. Navigate nested archives by
  record identity, including unknown names. Filter the current scope by name
  or hash, sort by name, type or size, and return using history.
- Read model geometry and linked textures, preserving unresolved links.
  Orbit keeps pixels per world unit constant. Returning from a texture keeps
  the camera. Test reset, zoom, panning, visible thumbnails and material maps.
- Read embedded texture dictionaries and streamed texture stores. Test layer
  selection, transparency, fit, zoom, missing items and malformed data.
- Compare a local Picador preview and a two-layer dictionary to the Python
  viewer. Run the executable from an isolated folder and check imports.
- Keep editing, registration, validators and the Import Wizard out of phase 1.
