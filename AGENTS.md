# RPF9 Explorer contributor instructions

Explorer owns archive browsing, asset inspection and the planned archive editing and registration tools. Work in the [Rust application](native/README.md). Keep it independent of Blender and the Blender Tools VI checkout. For historical behaviour comparisons, consult the [v0.1.0 reference](https://github.com/Nazzgy/RPF9-Explorer/tree/v0.1.0/explorer).

## Work across both repositories

Treat [Blender Tools VI](https://github.com/Nazzgy/Blender-Tools-VI) and [RPF9 Explorer](https://github.com/Nazzgy/RPF9-Explorer) as one modding workflow with two independent applications. Read [the shared roadmap](docs/shared-workflow.md#shared-roadmap) and the local README before planning work.

- For changes to native file formats, names, IDs, LODs, textures, metadata, import or export behaviour, inspect both repositories. Read the other project's AGENTS.md and relevant code and tests. Use the GitHub repository if the other checkout is absent.
- Trace each affected file from the writer to the reader. Coordinate changes in both repositories when both need updates. Keep local work local when the other side is already compatible. If the other repository is unavailable, state what remains unverified.
- Keep `docs/shared-workflow.md` identical in both repositories. When the workflow or priorities change, update both copies and compare them. Distinguish planned features from released capabilities.
- Use the relevant tests documented in each affected repository. For a changed format, check a representative export against the corresponding reader where available. Report export readback, Explorer preview, archive persistence and in-game results separately. Identify any steps you could not run.

## Priorities and integration

Follow the roadmap order unless the user changes priorities.

1. Preserve the read-only features of the Rust viewer and verify them with the native tests.
2. Finish Blender Tools VI in Python.
3. Complete RPF9 archive editing and Explorer, including manual drag and drop, preview, save and reopen.
4. Implement the optional Import Wizard for type selection, configuration and registration. Keep basic file import available independently.

Use native GTA VI files as the handoff. The user exports to a folder and manually drops files into Explorer each time. Do not introduce live communication, file watching, automatic reimport, a required private manifest or a dependency on the other running application.
