# Blender Tools VI and RPF9 Explorer

[Blender Tools VI](https://github.com/Nazzgy/Blender-Tools-VI) creates and edits GTA VI assets in Blender.
[RPF9 Explorer](https://github.com/Nazzgy/RPF9-Explorer) is the desktop application for browsing archives, inspecting assets and, in a future release, applying changes to archives.

**The two tools work together through native GTA VI files.** Export to a folder, drag the files into an open archive, check the preview and save. To update an asset, export it again and drop the new files onto the same destination.

## What works today

| Release | Available now | Still to verify or implement |
| --- | --- | --- |
| Blender Tools VI 0.14.0 | Editable rigs, steering and wheel travel preview, and experimental export to three ZFT files with embedded textures, with or without a template | In-game behaviour and support for more asset types |
| RPF9 Explorer 0.3.0 | Standalone Rust viewer with read-only RPF9 browsing, model previews and texture inspection. The source build includes a command to inspect loose pickup files. | Dropping assets **into** an archive, previewing the exported set with its embedded textures, adding or replacing entries and saving changes |

The [Raptor Police guide](https://github.com/Nazzgy/Blender-Tools-VI/blob/main/docs/vehicle-addon.md) follows `fordraptor` from Blender Tools VI to the current export boundary. Direct registration with stock VISE is under investigation. Vehicle Forge is a separate compiler and is not required for native ZFT export.

The rest of this document describes the intended workflow. Each repository's README lists its current release capabilities.

## Shared roadmap

Work proceeds in this order across both repositories.

1. **Rewrite RPF9 Explorer in Rust.** Reproduce the current Python application's archive browsing, search, model previews and texture inspection. Use the existing viewer as the reference and verify that the Rust build runs independently of Blender Tools VI.
2. **Finish Blender Tools VI.** Complete and validate native import and export in the Python extension. Add the [Model Validator](#model-validator). Start with vehicles, then cover the other categories in the [asset roadmap](#asset-roadmap). Include the [vehicle skeleton audit](#vehicle-skeleton-audit) and use its findings to decide which rig presets to build.
3. **Finish RPF9 archive editing and Explorer.** Support manual drag and drop, adding and replacing entries, previewing pending changes, saving and reopening archives. Add the [Asset Validator](#asset-validator) with [checks by model type](#checks-by-model-type). Complete the [Explorer modules](#explorer-modules) and verify the end-to-end workflow with exported files. Basic archive editing must work on its own.
4. **Add the [Import Wizard](#import-wizard) to Explorer.** This is a later feature, planned only after the first three phases. It will guide users through asset configuration and registration when needed.

### Vehicle skeleton audit

**Phase 2 · First audit complete.** The [vehicle rig guide](https://github.com/Nazzgy/Blender-Tools-VI/blob/v0.14.0/docs/wiki/Vehicle-rig-generator.md) covers 327 models in build 1.0.2.1. Repeat the checks below for other builds and before adding layouts. In-game joint behaviour still needs testing.

1. **Inventory every vehicle.** Record the build, vehicle type, model, source archive and available ZFTs. Compare the skeleton and part bindings across all available LODs. List missing or unreadable files separately so gaps in coverage stay visible.
2. **Compare rigs by vehicle type.** Record exact bone names and IDs, parent relationships, rest positions, local axes, pivots, joint limits and mesh and collision assignments. Check variations such as axle count, door and seat layout, steering side, bonnet and tailgate. Document recurring patterns, optional bones and exceptions with example models.
3. **Test the findings.** For representative vehicles and exceptions, compare Blender poses and exported ZFT readback with the original data. Check wheel centres, steering and panel hinges. Record in-game results separately. Matching names alone cannot confirm correct movement.

**Configurable rig generator · 29 layouts in 0.14.0.** Extend **New Vehicle Rig** only for vehicle types whose naming, hierarchy and joint behaviour the audit confirms. Let authors select a verified vehicle type and supported options such as axles, doors, seats, steering side, bonnet and boot. Generate an editable armature with the verified names and parents, then let authors align pivots to their mesh. For layouts with conflicting or incomplete evidence, keep manual rigging available and document the differences before adding a preset.

## Model Validator

**Phase 2 · Planned for Blender Tools VI.** Bring the existing vehicle **Check Inputs** checks into one validator that chooses additional checks by model type. Run it on the Blender scene before export and read back the exported files afterwards.

- **Geometry and transforms.** Find invalid vertices, degenerate triangles, inconsistent normals, unexpected scale and unapplied transforms. Flag unusually high triangle counts for review against the intended LOD.
- **Materials and textures.** Check UV sets, empty material slots, missing images, shader compatibility, texture dimensions, formats, colour spaces and channel assignments.
- **Structure.** Check object names, required LODs, bounds and collision shapes for the selected type. Identify the affected object and level when a part is missing or bound differently.
- **Export readback.** Reopen the output and compare the expected files, geometry, material bindings, embedded textures and rig assignments with the validated scene.

## Asset Validator

**Phase 3 · Planned for RPF9 Explorer.** Validate native files from any authoring tool on manual drop and again before saving pending archive changes. Run independently of Blender and the Import Wizard. In phase 4 the wizard will reuse these checks.

- **Files and dependencies.** Check the resource header, format and version, internal structure, companion files and embedded or external references. Resolve references against both the pending changes and the target installation.
- **Identity and configuration.** Compare destination paths, names, IDs and hashes with existing and pending entries. Distinguish an intentional replacement from an accidental conflict. Show which other assets use a shared record.
- **Registration.** Where required, check configuration records and links to the correct asset or parent. Report file validity and registration separately so an **Import Only** operation can leave a valid file unregistered.
- **Archive readback.** Reopen the saved archive and verify that the changed entries and their references match the reviewed version.

## Checks by model type

Apply each check only where relevant to the selected type, subtype and game build. Base mandatory rules on verified stock files. Document exceptions and flag uncertain cases for review.

| Model type | Model Validator · Blender Tools VI | Asset Validator · RPF9 Explorer |
| --- | --- | --- |
| Vehicle | Check the skeleton against the [vehicle skeleton audit](#vehicle-skeleton-audit), wheel centres and axles, door and panel hinges, seats, rigid bone assignments and collision bindings across LODs. | Check the ZFT set, consistent skeleton and model IDs, vehicle registration, handling references, lights and wheel configurations. |
| Building / interior | Check dimensions, bounds, collisions, LOD alignment and room or portal geometry where present. | Resolve archetypes, placement records, distant LODs, collision resources and interior links. |
| Prop | Check origin, pivot, scale, collision and physics settings for static or dynamic use. | Check the object definition, static or dynamic flags and referenced collision and physics data. |
| Character | Check bone hierarchy, bind pose, unweighted vertices, weight sums and deformation in test poses. | Match the character definition to the skeleton, meshes and referenced animation tracks. |
| Clothing | Check the target skeleton, skin weights and clipping against the chosen body in test poses. | Resolve the outfit or kit, clothing slot, compatible character rig and texture variants. |
| Weapon | Check bones, attachment points, moving parts and their pivots. | Match the weapon definition to its model, components and attachment references. |
| Vegetation | Check alpha masks, cutout shaders, LOD transitions and any required vegetation attributes. | Check vegetation settings, material and texture references and LOD resources. |
| Vehicle component | Check fit against the parent vehicle, attachment bone, pivot and LOD alignment. | Verify the parent ID, part slot, target bone and mod kit or preset references. |

## Validation results and fixes

Both tools should offer **Validate All** and **Validate Selected**. Each result should identify the object or archive entry, explain the finding and suggest an action.

- **Error** marks a confirmed failure. **Warning** calls for inspection. **Info** describes what was found. **Passed** means the check ran successfully. Mark checks that lack required data as **Not checked**.
- Let users select the affected object, locate a missing image or open the referenced record. **Fix Selected** should preview only supported corrections, apply them on confirmation and rerun the affected checks.

For example, Blender should flag a movable front door bound to the body and let the user select its mesh. Explorer should identify a missing handling record even if the vehicle renders correctly. Neither result proves how the vehicle behaves in game.

## First shared workflow — a vehicle

1. **Export in Blender.** Choose a compatible template or **Build without a template** with an authored rig and collision shapes. One pickup spawned in an isolated test with separate registration data. The exporter does not register vehicles. Choose a new output folder and run **Export Vehicle**. For the Raptor sample, the four levels of detail (LODs) produce these three files.

   | File | LODs | Textures |
   | --- | --- | --- |
   | `fordraptor_hi.zft` | High | Embedded |
   | `fordraptor_mid.zft` | Mid and Low | Embedded |
   | `fordraptor.zft` | Base | Embedded |

   With **Body deformation grid** enabled, Base owns the shared deformation cells. Keep all three files from the same export together even when only one level changed. Blender checks rest geometry and cell bindings. Explorer's source example `check_vehicle` inspects a complete loose pickup package with three ZFTs, two ZDRs and four ZMTs. It does not write archives or validate driving physics.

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

- **Handling Editor** is planned for phase 3. Open a vehicle's handling record, inspect which vehicles share it and edit driving properties such as braking and suspension. Review affected vehicles before saving. For a new car, support a separate record so tuning it can leave the donor unchanged.
- **World Editor** streams the world around the camera. Select a building to see its transform, source archive, model and other instances. **Show in Explorer** opens the corresponding resource. Replacing one instance changes only that placement. Replacing a shared model can affect every use, so show the affected instances first. Check distant LODs, collision and interior links separately.
- **Animation Editor** lets the user choose a game character or skeleton, search game clips and preview an imported clip. Check bone compatibility and report unmatched tracks. Include timeline scrubbing, speed, looping, a skeleton overlay and an in-place or root-motion view.
- **Model and texture viewers** provide the same inspection tools for original files and pending replacements. Preserve the selection and camera when switching between a model and its textures.

## Import Wizard

**Planned for phase 4.** After a manual drop, Explorer will show a preview and ask how the asset will be used. Group related files such as the three Raptor ZFTs into one import. A file extension alone may leave several valid choices.

1. **Confirm the asset type.** Suggest a type from the file contents and let the user override it. Offer vehicles, vehicle components, characters, clothing, buildings, world objects, vegetation, weapons, animations and textures. Ask for a subtype when it affects the configuration.
2. **Choose the operation.** Offer only the modes that apply to the selected type.

   | Mode | Intended result |
   | --- | --- |
   | Create New | Prepare a new asset with its own identity and any required registration records. Preserve the original template asset. |
   | Replace Existing | Select the existing asset to update and show which references may be affected. |
   | Add to Existing | Attach a component to a selected parent, such as a bumper to a vehicle. |
   | Import Only | Add the files to the archive without generating configuration or registration records. |

3. **Configure the asset.** In **Basic** mode, ask for a name, a compatible game template or parent, and any missing choices. In **Advanced** mode, expose the destination, identifiers, references and editable configuration values. Generate only the files or shared table entries required by the selected type and supported game build. Some assets need only a reference from their parent.
4. **Validate and review.** Check for conflicting IDs, missing files, incompatible rigs and unresolved references. For each issue, link to the affected item and explain what the user must supply. Offer automatic fixes only where the result can be verified. Show all planned additions and replacements before applying them. Cancelling leaves the archive unchanged.

### Example — register a vehicle or add a part

For a new `fordraptor`, select **Vehicle → Create New** and choose a compatible stock pickup. Preview the proposed model ID, handling, seats, wheels, lights and sound references. If the user changes handling, prepare a separate record so the original pickup keeps its settings. Flag any registration step that still needs manual work or in-game verification.

For a new bumper, select **Vehicle Component → Add to Existing**, choose the parent vehicle and check the attachment bone and mod kit. The wizard should show exactly which part entry and parent references will change.

## How to verify compatibility

For each new asset type, document the native files it produces, any external dependencies and the builds tested. Check the workflow with the other application closed.

- Drop a new export, inspect it, save it and reopen the archive.
- Change a visible detail in Blender and export again. Explorer should keep the old version until the user drops the new files.
- Cancel a replacement and confirm the original is intact. Repeat the drop, accept the replacement and verify the updated detail after reopening.
- Try an invalid file and a missing dependency. Explorer should identify the problem and preserve unrelated entries.

Record offline readback, Explorer preview, archive persistence and in-game tests separately.

This document is maintained as `docs/shared-workflow.md` in both repositories. Update both copies together when the workflow changes.
