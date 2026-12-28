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
4. Enter `first_room` in **Map name**, then click **Save**. Check the message in the editor and look for `assets/maps/first_room.json`. Use **Load** with the same name to reopen it. Loading replaces unsaved edits.

To explore the textured example, load `test`. Give it a new name before saving to keep the original intact.

## Controls

| Where | Input | Action |
| --- | --- | --- |
| Both | Tab | Switch between the plan and the 3D preview |
| Both | Left Alt + S / Left Ctrl + L | Save / load by name |
| 2D | Middle drag / wheel | Pan / zoom |
| 2D · Draw Sector | Click corners, then Enter or right-click | Close the polygon. Esc cancels. |
| 2D · Obstacle | Drag a rectangle inside a sector | Place a box |
| 2D · Select | Drag a vertex or obstacle | Move geometry |
| 2D · Select | [ / ] | Lower / raise a floor or obstacle bottom. Hold Shift for the upper surface. |
| 3D | Hold right mouse / WASD | Look around / move horizontally |
| 3D | Q / E · Shift | Descend / ascend · move faster |
| 3D | Drag a height handle | Adjust a selected surface |

## Open in Jade

The editor and renderer use **version 1 JSON**, but have separate asset directories. Copy your map into Jade’s `assets/maps/` and copy any textures it references at the same relative paths under `assets/`. Set `MAP_NAME` in Jade’s `src/map/save.rs` to the file stem (for example `first_room`) and run `cargo run --locked` from Jade’s root.

- Prefer convex sectors. Keep the spawn point `(50, 50)` inside a sector and clear of obstacles. Every sector needs more than `1.6` units of headroom. The editor allows drafts that do not yet meet these gameplay requirements.
- Save checks polygon closure, portal pairs, texture paths and vertex references before replacing a file. Adding a standalone wall or deleting a corner can leave an open outline. If Save reports an open polygon, repair the outline or reload a known good copy.
- The 3D camera flies freely. Test movement and collision in Jade itself.

## Development

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

See the [architecture guide](GUIDE.md) for the editing systems and [`src/save`](src/save) for format checks and regression tests.

[MIT](LICENSE) covers the code. Check the original terms of individual textures before redistributing them.
