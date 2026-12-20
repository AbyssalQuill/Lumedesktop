# The original launchpad

Extracted from `native-rebuild/platform/windows/dock/launchpad_window.{h,cpp}`
(**L**), `core/dock/dock_model.cpp` (**M**), `apps/shell/dock_session.cpp`
(**S**) and `platform/windows/organizer/organizer_text.cpp`. Line numbers
are the original's. The same window class also draws the dock's collection
popup (`Presentation::CollectionPopup`, "compact").

## What it lists (M:395-449, S:355-368)

- The files on the **desktop** (user `FOLDERID_Desktop` and
  `FOLDERID_PublicDesktop`, hidden and system files skipped) plus the paths
  in `added`, minus the desktop paths in `removed`. Duplicates by path key;
  an added path that is also on the desktop counts as added.
- Each launchpad **collection** (`collections`) is one tile; its member paths
  disappear from the flat grid. A tile previews its first four members.
- Order: items whose key is in `order` (paths, or `collection:<id>`) keep that
  order; the rest follow, sorted by search key, then by name.
- Names: file display name, `.lnk`/`.url` extension removed.
- Search (M:463): the query split on whitespace; every term must occur in the
  item's search key. Search key = NFKC-normalized, lowercased text.

## Layout (L:160-262), DIPs

- Panel 900 × 540 × `launchpadScale`%, corner radius 32. Not maximizable
  (`MaximizeAvailable = false`).
- Search field: width `max(160, min(640, width − 96 − 38 − 12))`, height 36,
  at y 24, centred together with the add button (38 × 38, 12 to its right,
  y 23).
- Grid: x 36, y 80, width − 72, height − 136. Columns
  `clamp(grid.w / (icon + 32), 1, 7)`, rows `clamp(grid.h / (icon + 38), 1, 3)`,
  icon = 52 × `launchpadIconScale`%.
- Cell = grid divided evenly. Icon side `min(icon, cell.w − 20,
  cell.h − 18 − 14)`, centred, top at `cell.y + (cell.h − side − 18 − 6) / 2`;
  label 12 px white α .95 centred, 6 below the icon, 18 high, fitted to
  `cell.w − 16`. Hit area: the cell inset 6 × 4.
- Pager (more than one page): "n / m" 14 px α .8 in a 100 × 30 box at
  y = height − 46; chevrons 30 × 30 at centre ∓ 96 / + 66, stroke 1.6, α .7
  (1 hovered, .2 disabled).
- Search glyph: ring r 5.2–6.6 at (field.x + 22, centre − 1), handle to
  +8.6, white α .8, stroke 1.5. Text box: field inset 40 left, 16 right, 8
  vertically; 14 px white α .95; placeholder 搜索桌面项目 α .55.
- Add button: plus, arms 7.5, stroke 1.7, white α .92; hover disc white α .10.
- Empty: 没有找到匹配的项目 (search) / 桌面上没有项目, 15 px α .6, centred in
  the grid.
- Search field and add button are **frosted glass panels** over the main glass
  (pill and circle); a collection tile too (radius .22 × side). The rest is
  drawn on the panel.

## Placement (L:1061-1104)

Bottom dock: centred in the work area, its bottom 16 DIP above the dock's
top (or the work area's bottom), top at least 16 below the work area's top.
Width `min(900·scale, work.w − 40)`, height `min(540·scale, space − 16)`;
refuses below 480 × 320. Other edges: the space beside the dock
(gap 16, minus 16 each way), placed against the dock like the preview
gallery (`dock_popup_bounds.h`).

## Motion (L:38-49, 540-640, 1420-1427, 1606-1617)

- Opens from a "droplet": width spread 0.5, height spread 0.72, both springs
  ω 17 ζ .97 to 1 (ε .001); fade spring ω 17.32 ζ .98 to 1 (ε .002). Panel
  sinks 12 DIP at the start and rises with the spread.
- Panel opacity `clamp(fade × 1.6)`. Content (icons, text) opacity
  `smoothstep((fade − .3) / .6)`; content scale `min(spreadX, spreadY)`,
  centred in the frame. Corner radius `32 × min(scale, 1)`.
- Close: spreads to `min(.92, min(spreadX, spreadY) − .04)`, fade to 0, all
  ω 30 ζ .9 (ε .002), sinking 12 again; ends when fade < .02.
- Items: position springs SLIDE, scale MAGNIFY to 1.12 dragged, 1.06 hovered,
  else 1. Turning a page starts the new page's items 35 % of the grid width
  to the side they come from, at scale .9.
- Reduced motion: no springs, instant.

## Input (L:2330-2600)

- Wheel turns pages. Clicking an item opens it (launch) and closes the
  launchpad. Chevrons turn pages.
- Drag (threshold 6 DIP, only without a search): the item follows the
  pointer at 1.12; the slot under it (nearest cell centre) opens; resting
  550 ms within 32 DIP of the grid's side turns the page; release saves the
  arrangement (`order`). Dropping on a collection tile moves the item in.
- Dragging out towards the dock hands the item to the dock (pin); away from
  it starts a shell drag of the file and closes the launchpad.
- Typing goes to the search field at once, even during the opening.
- Esc or another program taking focus closes it. Right click: item menu
  (open, remove from launchpad, collection actions), background menu.
- The material follows the dock's (liquid, frosted, acrylic, none); frosted
  uses the widgets' optics (profile 1), liquid the dock's (3).
