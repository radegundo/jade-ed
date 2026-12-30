# Edit a Nightfall encounter

Open a station, move a guard and launch the edited pair from the same window. The sector editor still handles walls, stairs and materials.

## Connect the game

Use sibling checkouts of this branch and [Jade](https://github.com/radegundo/jade) with the matching Steam Siding build. Start in the Jade-ed repository root. The game must support `--check-encounter` and `--nightfall`.

```sh
(cd ../jade && cargo build --release --locked)
export JADE_NIGHTFALL_ASSET_ROOT="$(cd ../jade && pwd)"
export JADE_NIGHTFALL_GAME="$JADE_NIGHTFALL_ASSET_ROOT/target/release/jade"
cargo run --release --locked -- --encounters nf_gallery
```

The asset root is the directory **containing** `assets/`. The game variable points to the executable. Use only a build you trust. To start from another station, replace `nf_gallery` with `nightfall`, `nf_platform` or `nf_siding`. Omit the arguments to start in the sector editor.

## Make your first pair

1. Select the sentry at (107, 50) in Gallery. Drag it one unit to the right, or enter 108 for its X coordinate. Try **Undo** and **Redo**.
2. Scrub through Rest, Charge and Fire. Arrowheads show which way a gate must be crossed. A dashed line identifies the guard it wakes.
3. Choose **Check** to run the game's validator. Give **Pair name** a new value such as `my_yard`. Choose **Save pair**. A revision stores the geometry and the encounter together.
4. Choose **Playtest**. The editor validates a temporary copy and opens the game. Close its window to return to the desk. Use **V** for low motion and **M** for mute.
5. Reopen the saved pair through **Open station** or run `cargo run --release --locked -- --encounters my_yard`.

## Edit a pressure vent

Choose **Open station → Steam Siding** to edit the existing grate. To create one on another plan, choose **+ Vent** and click a clear patch of floor. Drag the centre or use the coordinate fields. **Rotate 90°** turns both the six-by-three footprint and the warning arrow. Undo and redo also restore timing changes.

Adjust **Idle**, **Warning**, **Blast** and **Cooldown** in ticks at 120 ticks per second. Choose **First shot** to preview a cycle, then pause or scrub the tick slider. The stock warning begins at tick 180 and release at 288. The cycle repeats at 462. Leave space for a route around the plate. Check the pair and use a new name before playtesting.

A station with a vent uses encounter version 2. Removing the vent returns it to version 1. The map format stays the same. Keep both JSON files from the same revision. If a prior project already uses the name `nf_siding`, open it from the saved list and save under a fresh name.

## Keep the drafts

Revisions live under `encounter-workshop/<name>/v000001/` and continue in numbered directories. The `CURRENT` file selects the saved revision. Back up the entire workshop. To share a particular revision, take the matching map and encounter JSON from its `assets/` subdirectories. Keep their names identical. Playtest uses disposable files, so use **Save pair** to retain edits.

The current sheet supports one spawn, three actors, up to two forward gates, one optional pressure vent and an optional exit. The plan shows authored anchors. Check moving enemies, shot clearance and stair occlusion in play. A missing photo shows an amber checker pattern in the sector editor. Saving preserves its original reference.
