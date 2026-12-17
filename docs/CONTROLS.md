# Controls

The port maps the game's mouse-driven interface onto the controller, touch screen and an on-screen
pointer.

| Input | Action |
| --- | --- |
| Left stick | Nudge for precise clicks; hold to accelerate. Release or reverse to restart at low speed. |
| Right stick up/down | Scroll. |
| A | Confirm / left-click at the current pointer position. |
| Touch | Move the pointer to the touched position and left-click. |
| B | Cancel, close dialogs, or go back. In the settings screen it runs BACK directly. |
| X | Open the save menu through the game's SAVE button. |
| Y | Open the load menu through the game's LOAD button. |
| L (hold) | Fast-forward. |
| R | Quick-save through the game's QSAVE button. |
| Plus | Open settings from the title screen; open MENU in-game. |
| Back (Minus) | Escape; during the story it toggles the game's emergency screen (the ESC-mode dummy screen). Press again to return. |
| D-pad | Directional input (including the left Joy-Con in JoyDual mode). |

## Pointer

The pointer is drawn as an overlay in the presentation pass, after the game frame, so it sits on
top of the game and never affects hit testing. Its artwork is baked into the build from
`engine/crates/yu-host-switch/assets/pointer.png` and `hand.png`; the hand replaces the arrow while
the pointer hovers a clickable game region. Touch moves the pointer and synthesises a click at that
point.

## Emergency screen

The game's own emergency screen is triggered by Escape: with `@es.ESCALLOW == 1` the scenario loop reads
`@es.GSD(115,17)` (the ESC mode shown in the game's settings: 0 minimises to the task tray, 1–3 shows
the built-in dummy picture, above 3 picks one at random). When the screen opens, the game pauses the
BGM, drops out of fullscreen, replaces the window caption with a decoy title and draws the dummy
picture over a black base; pressing Escape again restores everything. The Switch has no task tray, so
the port maps ESC mode 0 to dummy picture 1, and the Minus button sends Escape: Minus opens the
emergency screen during the story and closes it on the next press.

## Text input

The system keyboard opens for game text fields (name entry, etc.); confirm with Plus or the
keyboard's OK key.
