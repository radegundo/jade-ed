# Jade-ed

**Draw a room in 2D. Press Tab and fly through it in 3D.**

Jade-ed is the Rust and Bevy map editor for [Jade](https://github.com/radegundo/jade). It stores the floor plan as connected polygons called *sectors*. Each sector has a floor and a ceiling. Where two sectors share an edge, a portal connects them, and differences in height become steps or lintels.

![Jade-ed’s 3D view with the texture browser and raised passage](docs/editor.png)

[First edit](#first-edit) · [Controls](#controls) · [Open in Jade](#open-in-jade) · [Architecture](GUIDE.md)

## Run locally

Use a graphics-capable desktop and a recent stable Rust toolchain. On Linux, install [Bevy’s native dependencies](https://github.com/bevyengine/bevy/blob/v0.19.0/docs/linux_dependencies.md) first. The clone includes a large texture library.

```sh
git clone https://github.com/radegundo/jade-ed.git
cd jade-ed
cargo run --locked
```

Run from the repository root. The editor starts with a built-in scene, not the last file you saved.

## First edit

1. Press **Tab** to see the floor plan. Choose **Select**, then click inside the smaller room.
2. Press **]** to raise its floor. Switch back to 3D and look at the step in the doorway.
3. Click a wall, pick a paint target in **Textures** and click a thumbnail. The preview updates as you edit.
4. Enter `first_room` in **Map name**, then click **Save**. Check the message in the editor and look for `assets/maps/first_room.json`. Use **Load** with the same name to reopen it. If **Unsaved changes** appears, choose **Keep editing** or **Discard and load**. A failed load leaves your edits and history intact.

### Open a finished map

Choose **Open map** and pick a layout. Save under a fresh name before editing to preserve the example. If the destination is another existing file, the editor asks before replacing it.

| Map | Try this in the editor | Materials |
| --- | --- | --- |
| [Atrium](assets/maps/atrium.json) | Trace the nine-room loop in plan view. | Copper and teal panels |
| [Foundry](assets/maps/foundry.json) | Compare floor heights along the eight-room switchback. | Furnace vents, steel grates and hazard stripes |
| [Tidal](assets/maps/tidal.json) | Fly below the canopy at the fork in the ten-room dock. | Painted portholes, blue tile and timber |

In **Textures**, choose **Jade originals** to find the shared materials without searching the legacy archive.

## Controls

| Where | Input | Action |
| --- | --- | --- |
| Both | Tab | Switch between the plan and the 3D preview |
| Both | Ctrl + S or Alt + S / Ctrl + L | Save / load by name |
| Both | Ctrl + Z / Ctrl + Shift + Z or Ctrl + Y | Undo / redo |
| 2D · Select | Delete or Backspace | Remove selection (not individual walls) |
| 2D | Middle drag / wheel | Pan / zoom |
| 2D · Draw Sector | Click corners, then Enter or right-click | Close the polygon. Esc cancels. |
| 2D · Obstacle | Drag a rectangle inside a sector | Place a box |
| 2D · Select | Drag a vertex or obstacle | Move geometry |
| 2D · Select | [ / ] | Lower / raise a floor or obstacle bottom. Hold Shift for the upper surface. |
| 3D | Hold right mouse / WASD | Look around / move horizontally |
| 3D | Q / E · Shift | Descend / ascend · move faster |
| 3D | Drag a height handle | Adjust a selected surface |

**Undo** keeps up to 64 map edits in memory. A drag counts once, including its final snap. Saving leaves history available; loading starts fresh. Undo is not a backup: save before closing. Click away from text fields to return shortcuts to the canvas.

## Open in Jade

### Playtest without copying files

Load `atrium` to explore a nine-room example. Save your changes under a new name, such as `courtyard`. With [Jade](https://github.com/radegundo/jade) checked out next to `jade-ed`, run these commands from the editor repository in a POSIX shell:

```sh
sh tools/playtest.sh courtyard --check  # validate without a window
sh tools/playtest.sh courtyard          # validate, then play
```

Use a sibling Jade checkout with `src/cli.rs` and support for `--check` and `--map`. The launcher uses the local Jade checkout and reads the editor’s saved JSON and textures in place. It does not copy files or save unsaved edits. Set `JADE_DIR` to the absolute path of a trusted Jade checkout if it is not at `../jade`. Use a simple name with letters, digits, underscores or internal hyphens.

![Atrium floor plan showing spawn, doors and a playable circuit](docs/atrium.svg)

### Manual transfer

The editor and renderer use **version 1 JSON**, but have separate asset directories. Copy your map into Jade’s `assets/maps/` and copy any textures it references at the same relative paths under `assets/`. From Jade’s root run `cargo run --locked -- --check first_room`, then `cargo run --locked -- --map first_room`.

- Prefer convex sectors. Keep the gold 2D cross at the fixed spawn point `(50, 50)` inside a sector and clear of obstacles. Every sector needs more than `1.6` units of headroom. The editor allows drafts that do not yet meet these gameplay requirements.
- Save checks polygon closure, portal pairs, texture paths and vertex references before replacing a file. Adding a standalone wall or deleting a corner can leave an open outline. If Save reports an open polygon, undo the last edit, repair the outline or reload a known good copy.
- The 3D camera flies freely. Test movement and collision in Jade itself.

## Development

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

See the [architecture guide](GUIDE.md) for the editing systems and [`src/save`](src/save) for format checks and regression tests.

[MIT](LICENSE) covers the code. Check the original terms of individual textures before redistributing them.
