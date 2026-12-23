# CommaHash design

Tokens live in `theme.json`, styled controls in `src/ui`, motion in `src/ui/motion.ts`. Screens are composed from those.

## Surfaces

- **Shell** (title bar, sidebar, panels, toolbars, dialogs): the app's own tokens; follows the light or dark appearance.
- **Page** (what a document holds): the `page-*` tokens. White with dark text by default, in both appearances; "Match app" in Settings gives it the shell's colors.
- **Code** (fenced blocks, Source view): follows the appearance, because the syntax colors do.

## Motion inventory

Reduced motion turns every line below into an instant change.

| Screen | Change | Motion |
| --- | --- | --- |
| Shell | Sidebar or side panel opens or closes | `animateLayoutChange`, `base` |
| Shell | Split view opens or closes | `animateLayoutChange`, `base` |
| Shell | Splitter dragged | None: follows the pointer 1:1 |
| Shell | Active pane changes | Its title goes from muted to foreground, `transition-colors`, `fast` |
| Sidebar | Files / Search | The segmented control's one indicator slides; the content swaps at once, for the keyboard is already in the field |
| Sidebar | Search runs | The count line changes in place; rows do not animate, results change with every key |
| Sidebar | Row hovered, pressed | Wash, `motionClass.row` |
| Side panel | Outline / Links | The segmented control's one indicator slides |
| Side panel | Current heading | Wash, `motionClass.row` |
| Menus | Open, close | Grow from the trigger, `motionClass.popup` |
| Dialogs | Open, close | Fade of the panel and its scrim |
| Settings | Switch, segmented choice | Thumb and indicator slide |
| Word and spreadsheet | Toolbar buttons hovered, pressed, on | Wash, `motionClass.control` and `iconControl` |
| Word and spreadsheet | Color, borders and other menus open, close | Grow from the trigger, `motionClass.popup` |
| Spreadsheet | Selection moves, cells scroll or zoom | None: they follow the keys, wheel and pointer 1:1 |
| Spreadsheet | A cell starts or stops being edited | None: the field takes the place of the cell, with its look |
| Spreadsheet | Scroll bar hovered, dragged | Its thumb darkens, `transition-opacity`, `base` |
| Spreadsheet | Another sheet is shown | The line under the tabs slides; the cells swap at once |
| Spreadsheet | Chart hovered, selected | Its border and handles fade in, `transition-colors`, `fast` |
| Spreadsheet | Formula help appears | None: it follows what is typed |
| Settings | Page color changes | None: a document recoloring in steps would flicker |
