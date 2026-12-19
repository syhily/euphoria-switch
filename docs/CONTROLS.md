# Controls

The port maps the game's mouse-driven interface onto the controller, touch screen, and an on-screen
pointer.

| Input | Action |
| --- | --- |
| Left stick | Move the pointer for precise clicks; hold to accelerate. Releasing or reversing resets it to low speed. |
| Right stick up/down | Scroll. |
| A | Confirm / left-click at the pointer position. |
| Touch | Move the pointer to the touched point and left-click there. |
| B | Cancel, close dialogs, or go back; runs BACK directly in the settings screen. |
| X | Open the save menu through the game's SAVE button. |
| Y | Open the load menu through the game's LOAD button. |
| L (hold) | Fast-forward. |
| R | Quick-save through the game's QSAVE button. |
| Plus | Open settings on the title screen; open MENU in-game. |
| Minus (Back) | Escape: during the story, toggle the game's emergency screen (see below). |
| D-pad | Directional input (including the left Joy-Con in JoyDual mode). |

## Pointer

The pointer is drawn as an overlay after the game frame, on top of the game image. Its artwork comes
from `crates/yu-host/assets/pointer.png` and `hand.png`; the hand replaces the arrow while hovering a
clickable game region. Hit testing uses the game pointer position, independent of the overlay artwork.

## Emergency screen

Minus sends Escape. During the story the scenario checks `@es.ESCALLOW == 1` and reads `@es.GSD(115,17)`
(the ESC mode in game settings: `0` task-tray minimize, `1`–`3` built-in dummy picture, above `3` a
random dummy picture). Opening the screen pauses BGM, exits fullscreen, sets a decoy window caption,
and draws the dummy picture over a black base; pressing Minus/Escape again restores them. The Switch
has no task tray, so the port maps ESC mode `0` to dummy picture `1` (`crates/yu-host/src/emergency.rs`).

## Text input

Game text fields (such as name entry) open the system keyboard on Switch; confirm with Plus or the
keyboard's OK key.
