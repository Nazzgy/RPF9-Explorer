# Blender Tools VI and RPF9 Explorer

[Blender Tools VI](https://github.com/Nazzgy/Blender-Tools-VI) creates and edits GTA VI assets in Blender.
[RPF9 Explorer](https://github.com/Nazzgy/RPF9-Explorer) is the desktop application for browsing archives, inspecting assets and, in a future release, applying changes to archives.

**The two tools work together through native GTA VI files.** Export to a folder, drag the files into an open archive, check the preview and save. To update an asset, export it again and drop the new files onto the same destination.

## What works today

| Release | Available now | Still to verify or implement |
| --- | --- | --- |
| Blender Tools VI 0.12.3 | Experimental vehicle export to three ZFT files with embedded textures and offline readback checks | In-game behaviour and support for more asset types |
| RPF9 Explorer 0.1.0 | Read-only RPF9 browsing, model previews and texture inspection. Dropping an archive or a game folder opens it. | Dropping assets **into** an archive, previewing the exported set with its embedded textures, adding or replacing entries and saving changes |

The rest of this document describes the intended workflow. Each repository's README lists its current release capabilities.

## First shared workflow — a vehicle

1. **Export in Blender.** With a compatible vehicle template and a prepared scene, choose a new output folder and run **Export Vehicle**. For the Raptor sample, the four levels of detail (LODs) produce these three files.

   | File | LODs | Textures |
   | --- | --- | --- |
   | `fordraptor_hi.zft` | High | Embedded |
   | `fordraptor_mid.zft` | Mid and Low | Embedded |
   | `fordraptor.zft` | Base | Embedded |

2. **Choose the destination in Explorer.** Open the target RPF9 archive, navigate to the desired folder and drag the three files from the file manager into the file list. Blender can be closed.
3. **Review the drop.** Explorer checks each file and shows which entries it would add or replace. An existing entry requires an explicit replacement choice. Show the affected paths and explain unsupported or invalid files before writing anything.
4. **Inspect the result.** Use the same model viewer and texture gallery used for original game assets. Prefer the selected resource's embedded textures. Resolve external references from the game data when needed and show missing links. The preview should show the pending version even when the archive still contains the original.
5. **Save and check.** Save the archive, reopen it and confirm that the model and textures match the preview. Changing a vehicle ID can require separate game registration. A successful preview or archive save does not establish in-game compatibility.

For another revision, repeat the export and drop. Editing, moving or deleting a source file after the drop must leave the pending or saved content unchanged.

## Independence of the two tools

- The user initiates every transfer. There is no live connection, background sync, file watcher or automatic reimport.
- Explorer accepts supported native resources from any authoring tool. It needs no running Blender process, Blender installation, `.blend` file, private manifest or conversion service.
- Blender Tools VI can export with Explorer closed or absent. Explorer handles archive changes. Blender Tools VI remains responsible for creating the assets.
- The intended architecture keeps the Blender extension in Python and moves the standalone Explorer to Rust. The current Python Explorer source build uses reader modules from Blender Tools VI and the portable EXE bundles them. This is a build detail of the current release. The planned Rust application should build independently.

## Asset roadmap

Vehicles are the first case because they exercise geometry, materials, multiple LODs, skeletons and collision together. The same export and drop workflow should extend to each supported category.

| Asset | Blender Tools VI | RPF9 Explorer |
| --- | --- | --- |
| Vehicles | Author meshes, rigid parts, materials, LODs and collision | Preview the vehicle, inspect its textures and compare LODs |
| Buildings, interiors and props | Create geometry, materials, LODs and collision | Locate instances in the world and preview a replacement |
| Characters and clothing | Edit body meshes, rigs, skin weights and clothing | Inspect a character with its outfit and check the rig |
| Animations | Import, edit and export clips for characters or objects | Play game clips and imported clips on compatible rigs |
| Weapons and vegetation | Prepare models, moving parts where applicable and LODs | Inspect geometry, materials and placement |
| Materials and textures | Configure shader inputs and export the required texture data | Inspect maps and distinguish embedded, external and missing textures |

## Explorer modules

**Explorer** stays the main window. Its toolbar opens specialized editors that share the selected game installation, resource index and pending changes. Each module has its own viewport and controls.

- **World Editor** streams the world around the camera. Select a building to see its transform, source archive, model and other instances. **Show in Explorer** opens the corresponding resource. Replacing one instance changes only that placement. Replacing a shared model can affect every use, so show the affected instances first. Check distant LODs, collision and interior links separately.
- **Animation Editor** lets the user choose a game character or skeleton, search game clips and preview an imported clip. Check bone compatibility and report unmatched tracks. Include timeline scrubbing, speed, looping, a skeleton overlay and an in-place or root-motion view.
- **Model and texture viewers** provide the same inspection tools for original files and pending replacements. Preserve the selection and camera when switching between a model and its textures.

## How to verify compatibility

For each new asset type, document the native files it produces, any external dependencies and the builds tested. Check the workflow with the other application closed.

- Drop a new export, inspect it, save it and reopen the archive.
- Change a visible detail in Blender and export again. Explorer should keep the old version until the user drops the new files.
- Cancel a replacement and confirm the original is intact. Repeat the drop, accept the replacement and verify the updated detail after reopening.
- Try an invalid file and a missing dependency. Explorer should identify the problem and preserve unrelated entries.

Record offline readback, Explorer preview, archive persistence and in-game tests separately.

This document is maintained as `docs/shared-workflow.md` in both repositories. Update both copies together when the workflow changes.
