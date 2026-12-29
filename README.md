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

Optional maps such as `observatory` appear under **Open map → Saved maps** when their JSON files are present in `assets/maps/`.

In **Textures**, choose **Jade originals** to find the shared materials without searching the legacy archive.

## Controls

| Where | Input | Action |
| --- | --- | --- |
| Both | Tab | Switch between the plan and the 3D preview |
| Both | Ctrl + S or Alt + S / Ctrl + L | Save / load by name |
| Both | Ctrl + Z / Ctrl + Shift + Z or Ctrl + Y | Undo / redo |
| 2D · Select | Delete or Backspace | Remove selection (not individual walls) |
| 2D | Middle drag or hold Space before left drag / wheel | Pan / zoom |
| 2D · Draw Sector | Click each corner once, then Enter or right-click | Close without repeating the first corner. Esc cancels. |
| 2D · Draw Wall | Click start then end | Right-click or Esc cancels the start. |
| 2D · Obstacle | Drag a rectangle inside a sector | Place a box |
| 2D · Select | Drag a vertex or obstacle | Move geometry |
| 2D · Select | [ / ] | Lower / raise a floor or obstacle bottom. Hold Shift for the upper surface. |
| 3D | Hold right mouse / WASD | Look around / move horizontally |
| 3D | Q / E · Shift | Descend / ascend · move faster |
| 3D | Drag a height handle | Adjust a selected surface |

Pan between clicks to keep an unfinished outline or wall start. Starting a pan during an obstacle drag cancels the stamp. If closing a sector fails, press **Esc** on the canvas and redraw. A rejected close does not split existing walls or clear redo.

**Undo** keeps up to 64 map edits in memory. A drag counts once, including its final snap. Saving leaves history available; loading starts fresh. Undo is not a backup: save before closing. Click away from text fields to return shortcuts to the canvas.

## Locate a problem

Open **Map inspector** under the filename. In **Select**, click a sector, an arrow to a neighbor, or a diagnostic. The plan frames the room, that side of the portal, the obstacle or the gold spawn cross. Selected geometry uses the usual orange highlight; the status line identifies the target. Use **Tab** to return to the fly camera. A jump changes the view and selection, not the document or undo history. Finish a drawing first: choosing another tool discards unfinished work.

The list follows settled edits (release the mouse after a drag), load, undo and redo. Numbers are current editor IDs. Each **G** number is a group connected by open portals. When spawn exists, G1 contains it. An arrow leads to the wall in the **current row**; hover for its vertical overlap. The opposite row lists the return side.

Pick either arrow for the same doorway. In **Textures**, paint **Wall lower** for the step or **Wall upper** for the lintel. Both records change together; undo once to restore both. To see the paint in 3D, the floors (lower) or ceilings (upper) must differ enough to form a face. Other openings between those rooms keep their own paint.

| Message | What to do |
| --- | --- |
| **Save blocked** | Repair the first structural error, or undo. The graph waits for a valid outline. If there are no safe coordinates to frame, read the status message. |
| **Jade check** | You can save the draft. Fix room height or spawn before trying to play. |
| **Review** | Check a closed opening, extra spawn overlap or disconnected island. Intentional separation is fine. The graph ignores obstacles and is not a walkability guarantee. |

## Open in Jade

### Playtest without copying files

1. Check the gold cross at (50, 50). Prefer the interior of a room. Touching a solid wall or closed portal is a play warning, even at an endpoint. An open seam alone is fine. Obstacles containing spawn block it when their top is above the floor and their bottom is below floor + 1.6. Check clearance in **every** sector, even isolated ones.
2. Save under a fresh name and verify the success message and actual filename. The **Playtest checklist** shows commands for the sanitized name, not proof the file exists or matches your edits. The UI never runs a shell.
3. Run the check below from the editor root, then the second command to recheck and play. Inspect the textures in game. Walk each intended route both ways with WASD, including steps and overhead obstacles. The editor fly camera is not a collision test.

Load `atrium` to explore a nine-room example. Save your changes under a new name, such as `courtyard`. With [Jade](https://github.com/radegundo/jade) checked out next to `jade-ed`, run these commands from the editor repository in a POSIX shell:

```sh
sh tools/playtest.sh courtyard --check  # validate without a window
sh tools/playtest.sh courtyard          # validate, then play
```

Use a sibling Jade checkout with `src/cli.rs` and support for `--check` and `--map`. The launcher uses the local Jade checkout and reads the editor’s saved JSON and textures in place. It does not copy files or save unsaved edits. Set `JADE_DIR` to the absolute path of a trusted Jade checkout if it is not at `../jade`. Use a simple name with letters, digits, underscores or internal hyphens.

![Atrium floor plan showing spawn, doors and a playable circuit](docs/atrium.svg)

### Manual transfer

The editor and renderer use **version 1 JSON**, but have separate asset directories. Copy your map into Jade’s `assets/maps/` and copy any textures it references at the same relative paths under `assets/`. From Jade’s root run `cargo run --locked -- --check first_room`, then `cargo run --locked -- --map first_room`.

- Prefer convex sectors. Keep the gold 2D cross at the fixed spawn point `(50, 50)` inside a sector and clear of obstacles. The eye (floor + `1.6` in single precision) must be strictly above the floor and below the ceiling. For a portal, use the higher floor and lower ceiling. For example, 10 to 11.6 fails; 10 to 11.61 fits. The editor allows drafts that do not yet meet these gameplay requirements.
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
