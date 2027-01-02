# Edit a Nightfall encounter

Open a station, move a guard and launch the edited pair from the same window. The sector editor still handles walls, stairs and materials.

## Connect the game

Use sibling checkouts of Jade-ed and [Jade](https://github.com/radegundo/jade). Start in the Jade-ed repository root. Jade builds Nightfall Preview by default, including support for [machine lineups](#choose-a-machine-lineup).

```sh
(cd ../jade && cargo build --release --locked)
export JADE_NIGHTFALL_ASSET_ROOT="$(cd ../jade && pwd)"
export JADE_NIGHTFALL_GAME="$JADE_NIGHTFALL_ASSET_ROOT/target/release/jade"
cargo run --release --locked -- --encounters nf_gallery
```

The asset root is the directory **containing** `assets/`. The game variable points to the executable. Use only a build you trust. Omit the arguments to start in the sector editor. To open another template, use **Open station** or replace `nf_gallery` in the command above.

| Open station | Command name | Colour preset |
| --- | --- | --- |
| Boiler Floor | `nightfall` | F1 |
| Gallery | `nf_gallery` | F2 |
| Platform | `nf_platform` | F3 |
| Steam Siding | `nf_siding` | F4 |
| Freight Yard | `nf_freight` | F8 |
| Spillway | `nf_spillway` | F9 |
| Viaduct | `nf_viaduct` | F10 |

## Make your first pair

1. Select the sentry at (107, 50) in Gallery. Drag it one unit to the right, or enter 108 for its X coordinate. Try **Undo** and **Redo**.
2. Scrub through Rest, Charge and Fire. Arrowheads show which way a gate must be crossed. A dashed line identifies the guard it wakes.
3. Choose **Check** to run the game's validator. Give **Pair name** a new value such as `my_yard`. Choose **Save pair**. A revision stores the geometry and the encounter together.
4. Choose **Playtest**. The editor validates a temporary copy and opens the game. If the game opens paused, press **Esc** to resume. Use **V** for low motion and **M** for mute. Close the game window to return to the desk.
5. Reopen the saved pair through **Open station** or run `cargo run --release --locked -- --encounters my_yard`.

## Edit a High Line station

Choose **Open station** and look under **High Line**. Each plan opens at **Fit**, with the entire station visible. These are the starting coordinates in the current templates.

| Station | Player spawn (X, Y) | Exit (X, Y) |
| --- | --- | --- |
| Freight Yard | 100, 80 | 630, 128 |
| Spillway | 100, 100 | 390, 550 |
| Viaduct | 100, 100 | 730, 190 |

Solid blocks have a grey fill. Blue dashed edges show overhead steel. Hover over a span to read the clearance below and its top height, both measured from the local floor. In Preview, jump from the low freight onto the split bars along a gallery lip. Run underneath to break a sightline. Guard markers still place actors on the floor.

1. Select **Player spawn**, a guard or **Exit** under **Markers** and click **Focus**. Where labels would overlap, the numbers on the plan match the guard slots.
2. Roll the wheel over the plan to zoom around the pointer. The **−** and **+** buttons zoom around the centre. Right-drag while zoomed in to pan. Click **Fit** to reset the view. Navigation leaves the sheet and its undo history alone.
3. Drag a marker with the left button or type its **X** and **Y**. Try moving a guard to a later yard or [assigning machines](#choose-a-machine-lineup). Select **Exit** and click **Focus** to inspect the boarding ring. Keep its centre more than one unit clear of solids, at least six units from spawn and at least three units beyond the last gate on X.
4. Choose **Check** for the game's validation, then **Save pair** under a fresh name. Use **Playtest** to walk the route and check that you can enter the exit ring after clearing the guards.

**Playtest** runs one standalone encounter with the three actors on the sheet, even for an untouched template. The game controls the relay positions and follow-up crews. To run the original High Line, press **F7** at the Jade Preview title screen. Each station has seven relays and eight crews of seven to nine machines. Only F7 dispatches the extra machines. In the editor's **Colours** window, **F7** focuses the hex field.

If an older saved pair shares the name `nf_siding`, `nf_freight`, `nf_spillway` or `nf_viaduct`, the command line opens your saved revision first. **Open station** lists templates and **Saved pairs** separately. Scroll to reach older entries. Playtest still works with a shared name. Old pairs keep their saved geometry and coordinates. If an earlier layout has lost its stock colours, choose the corresponding preset and **Apply**. Save edits under a fresh name to keep both versions.

## Choose a machine lineup

Point `JADE_NIGHTFALL_GAME` at the Preview executable from [Connect the game](#connect-the-game). **Check**, **Save pair** and **Playtest** all use it.

1. Turn on **Preview machines** beside **Markers**. The first lineup is Stilt, Chime and Surveyor.
2. Choose a machine beside each numbered guard. Repeats are allowed. Select a guard to edit its position, health, wake gate and first shot. The plan shows its starting point. Use **Playtest** to see how it moves and attacks.
3. Use **Undo** and **Redo** to compare lineups. **Save pair** writes version 4, with `"lineup": [1, 8, 9]` for the default trio. Each number is a machine ID from 1 to 16, in actor order. Vents and colours remain optional.

Turn off **Preview machines** to restore the saved sentry and flanker patrols. Save a new revision to use it in the regular game. **Undo** brings back the previous lineup.

The regular game reads versions 1–3. To test that build separately, run `(cd ../jade && cargo build --release --locked --no-default-features --target-dir target/regular)` and point `JADE_NIGHTFALL_GAME` at `$JADE_NIGHTFALL_ASSET_ROOT/target/regular/release/jade` before starting Jade-ed.

## Change the station colours

Press **F6** or click **Colours** beside **Station**. The preview shows the masonry (1–5) and reflected light (6–8). Enemies and the HUD keep their own colours.

1. Start with the current colours or copy a preset. The top row uses **F1–F4**. Press **F8** for Freight Yard, **F9** for Spillway or **F10** for Viaduct.
2. Click a swatch or press **1–8** outside a text field. Drag the RGB values or press **F7** to focus **Hex**. Try Gallery, select **8**, then press **F7**, **Ctrl+A** and type `92ECFF` for pale blue light.
3. Keep all eight colours distinct. Each group must run from dark to light. Choose **Apply** or press **Ctrl+Enter**. **Undo** and **Redo** cover the whole change in one step. **Esc** discards the draft.

To remove custom colours, press **F5** for **Reset to stock**, then **Apply**. The editor and Jade Preview recognise a renamed station by its layout. Unrecognised layouts use Boiler Floor. Picking a preset still counts as a custom palette, even if it matches the station.

Choose **Playtest** to see the result and **Save pair** to keep it.

## Edit a pressure vent

Choose **Open station → Steam Siding** to edit the existing grate. To create one on another plan, choose **+ Vent** and click a clear patch of floor. Drag the centre or use the coordinate fields. **Rotate 90°** turns both the six-by-three footprint and the warning arrow. Undo and redo also restore timing changes.

Adjust **Idle**, **Warning**, **Blast** and **Cooldown** in ticks at 120 ticks per second. Choose **First shot** to preview a cycle, then pause or scrub the tick slider. The stock warning begins at tick 180 and release at 288. The cycle repeats at 462. Leave space for a route around the plate. Check the pair and use a new name before playtesting.

## Keep the drafts

The map format stays the same. With **Preview machines** off and stock colours, the encounter file uses **version 1** without a vent or **version 2** with one. Custom colours use **version 3** with or without a vent. For an older build, reset to stock and save a new revision. Remove the vent too if the build only reads version 1.

Revisions live under `encounter-workshop/<name>/v000001/` and continue in numbered directories. The `CURRENT` file selects the saved revision. Back up the entire workshop. To share a particular revision, take the matching map and encounter JSON from its `assets/` subdirectories. Keep their names identical. Playtest uses disposable files, so use **Save pair** to retain edits.

The current sheet supports one spawn, three actors, up to two forward gates, one optional pressure vent and an optional exit. The plan shows authored anchors. Check moving enemies, shot clearance and stair occlusion in play. A missing photo shows an amber checker pattern in the sector editor. Saving preserves its original reference.
