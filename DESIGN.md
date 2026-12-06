---
name: WinControl
description: Windows 11-style Snap Layouts for Windows 10, drawn to look like part of Windows.
colors:
  accent-system: "#0078D4"
  accent-fill-light: "#0067C0"
  accent-fill-dark: "#4CC2FF"
  surface-light: "#F9F9F9"
  surface-dark: "#2C2C2C"
  stroke-light: "rgba(0,0,0,0.08)"
  stroke-dark: "rgba(255,255,255,0.09)"
  text-light: "#1A1A1A"
  text-dark: "#FFFFFF"
  text-secondary-light: "#5C5C5C"
  text-secondary-dark: "#C5C5C5"
  text-disabled-light: "#A0A0A0"
  text-disabled-dark: "#7A7A7A"
  hover-tile-light: "rgba(0,0,0,0.04)"
  hover-row-light: "rgba(0,0,0,0.05)"
  hover-dark: "rgba(255,255,255,0.06)"
  zone-light: "#FFFFFF"
  zone-dark: "#3B3B3B"
  zone-stroke-light: "#868686"
  zone-stroke-dark: "#8A8A8A"
  keycap-light: "#FFFFFF"
  keycap-dark: "rgba(255,255,255,0.06)"
  keycap-stroke-light: "rgba(0,0,0,0.16)"
  keycap-stroke-dark: "rgba(255,255,255,0.18)"
  button-light: "#FFFFFF"
  button-hover-light: "#F6F6F6"
  button-dark: "#373737"
  button-hover-dark: "#3D3D3D"
  overlay-zone-fill: "rgba(128,128,128,0.16)"
  overlay-zone-stroke: "rgba(255,255,255,0.7)"
  overlay-zone-ring: "rgba(0,0,0,0.5)"
  overlay-stroke-light: "rgba(0,0,0,0.10)"
  overlay-stroke-dark: "rgba(255,255,255,0.12)"
typography:
  title:
    fontFamily: "Segoe UI, Leelawadee UI"
    fontSize: "14px"
    fontWeight: 600
    lineHeight: "normal"
  body:
    fontFamily: "Segoe UI, Leelawadee UI"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: "normal"
  body-strong:
    fontFamily: "Segoe UI, Leelawadee UI"
    fontSize: "13px"
    fontWeight: 600
    lineHeight: "normal"
  caption:
    fontFamily: "Segoe UI, Leelawadee UI"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: "normal"
  keycap:
    fontFamily: "Segoe UI, Leelawadee UI"
    fontSize: "11px"
    fontWeight: 400
    lineHeight: 1
rounded:
  zone: "3px"
  control: "4px"
  tile: "6px"
  surface: "8px"
spacing:
  xxs: "2px"
  xs: "4px"
  sm: "6px"
  md: "8px"
  lg: "12px"
  xl: "16px"
components:
  flyout:
    backgroundColor: "{colors.surface-light}"
    rounded: "{rounded.surface}"
    padding: "6px"
    width: "394px"
  picker:
    backgroundColor: "{colors.surface-light}"
    rounded: "{rounded.surface}"
    padding: "14px 16px 16px"
    width: "584px"
  layout-tile:
    rounded: "{rounded.tile}"
    padding: "8px 8px 6px"
  layout-tile-hover:
    backgroundColor: "{colors.hover-tile-light}"
  zone-miniature:
    backgroundColor: "{colors.zone-light}"
    rounded: "{rounded.zone}"
  zone-miniature-hover:
    backgroundColor: "{colors.accent-fill-light}"
  keycap:
    backgroundColor: "{colors.keycap-light}"
    textColor: "{colors.text-secondary-light}"
    typography: "{typography.keycap}"
    rounded: "{rounded.control}"
    padding: "0 4px"
    height: "18px"
  menu:
    backgroundColor: "{colors.surface-light}"
    rounded: "{rounded.surface}"
    padding: "4px"
    width: "316px"
  menu-item:
    textColor: "{colors.text-light}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 12px 0 10px"
    height: "32px"
  menu-item-hover:
    backgroundColor: "{colors.hover-row-light}"
  menu-item-disabled:
    textColor: "{colors.text-disabled-light}"
  assist-panel:
    backgroundColor: "{colors.surface-light}"
    rounded: "{rounded.surface}"
    padding: "14px 8px 8px"
    width: "340px"
  assist-row:
    textColor: "{colors.text-light}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 8px"
    height: "40px"
  assist-row-hover:
    backgroundColor: "{colors.hover-row-light}"
  button-standard:
    backgroundColor: "{colors.button-light}"
    textColor: "{colors.text-light}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 16px"
    height: "32px"
  button-standard-hover:
    backgroundColor: "{colors.button-hover-light}"
  drag-zone:
    backgroundColor: "{colors.overlay-zone-fill}"
    rounded: "{rounded.surface}"
  status-pill:
    backgroundColor: "{colors.surface-light}"
    textColor: "{colors.text-light}"
    typography: "{typography.body}"
    rounded: "{rounded.surface}"
    padding: "8px 14px"
---

# Design System: WinControl

## Overview

**Creative North Star: "The Feature Windows Forgot to Ship"**

Every WinControl surface should read as a Windows system flyout, not as an app with its own skin. The world is Fluent as it appears on Windows 10: solid light-grey or charcoal surfaces standing in for acrylic, 8px corners, 1px hairline strokes, a soft two-layer drop shadow, Segoe UI at small system sizes, and the user's own Windows accent as the only colour. Nothing is branded; the product disappears into the shell.

Density is system-flyout density: 12-14px type, 32-40px rows, 2-8px gaps. Surfaces appear for a second mid-task, so they are compact and quiet at rest, and the accent appears only where an action will happen (the zone the window will land in, the hovered state). Layout tiles are miniatures of the monitor; the signature moment is a zone filling with the accent exactly where the window will go.

Light and dark follow the Windows app setting (`AppsUseLightTheme`). Every token below exists in a light and a dark form; the frontmatter components show the light form, and the dark form swaps each `-light` token for its `-dark` sibling. The old look (dark navy panel with neon-blue zones, stock Win32 tray menu, ARGB constants in `src/renderer.rs`) is replaced by this document.

**Key Characteristics:**
- Native Windows 10 Fluent, played straight; no WinControl branding on any surface.
- Solid surfaces (#F9F9F9 light, #2C2C2C dark) with a 1px hairline and soft shadow; no painted acrylic or blur.
- System accent only, read from the Windows AccentPalette, only on hover, selection and the landing zone.
- Segoe UI at 11-14px, with Leelawadee UI for Thai.
- Every shortcut is visible as a keycap, never required.

### Implementation units

All px values are at 100% scale; multiply by the monitor's DPI scale (per-monitor DPI) before drawing with GDI+. rgba() colours map to GDI+ ARGB as `alpha = round(a * 255)`, for example `rgba(0,0,0,0.08)` is `0x14000000`; the sidecar `.impeccable/design.json` lists the ARGB for every token.

## Colors

A neutral Windows palette with exactly one colour, and that colour belongs to the user.

### Primary
- **System Accent** (`accent-system`, the user's Windows accent; default shown): never drawn directly. It is the key into the Windows `AccentPalette` registry value.
- **Accent Fill, light** (`accent-fill-light`): `AccentDark1` from the AccentPalette. Fills the hovered/selected zone miniature in light mode and draws the 2px stroke of the active drag zone.
- **Accent Fill, dark** (`accent-fill-dark`): `AccentLight2` from the AccentPalette. Same roles in dark mode.
- **Accent Tint** (accent fill at 42% alpha, `0x6B` alpha): the active drag-to-snap zone's fill. Derived, not a separate token.

The mockups approximate non-default accents with a lighten/darken mix; that is a mockup stand-in. The app reads the real AccentPalette entries.

### Neutral
- **Flyout Surface** (`surface-light` / `surface-dark`): every floating panel: maximize-hover flyout, picker, Snap Assist panel, tray menu, drag status pill.
- **Hairline** (`stroke-light` / `stroke-dark`): 1px border around every surface, the picker's hint-row divider, Snap Assist's footer divider, and tray-menu separators.
- **Overlay Hairline** (`overlay-stroke-light` / `overlay-stroke-dark`): the slightly stronger stroke on the drag status pill and its inner divider, which sit directly on the wallpaper.
- **Primary Text** (`text-light` / `text-dark`): titles, menu items, window titles, button labels.
- **Secondary Text** (`text-secondary-light` / `text-secondary-dark`): target window name, tile labels, hint row, menu shortcut column, keycap labels.
- **Disabled Text** (`text-disabled-light` / `text-disabled-dark`): disabled menu items and their shortcuts.
- **Hover Wash** (`hover-tile-light`, `hover-row-light` / `hover-dark`): translucent wash behind a hovered layout tile (4% black) or list row and menu item (5% black); 6% white in dark for both.
- **Zone Miniature** (`zone-light` / `zone-dark`, stroked with `zone-stroke-light` / `zone-stroke-dark`): the resting zones inside layout tiles. The mid-grey stroke keeps them above 3:1 against the surface.
- **Keycap** (`keycap-*`, `keycap-stroke-*`): keycap face and border.
- **Standard Button** (`button-*`): Snap Assist's "Leave empty" button face and its hover.
- **Overlay Zone** (`overlay-zone-fill`, `overlay-zone-stroke`, `overlay-zone-ring`): resting drag-to-snap zones over the desktop. Theme-independent, because they sit on arbitrary wallpaper: a neutral grey wash, a white inner line and a dark outer ring so the edge reads on both light and dark wallpaper. Snap Assist's empty-space placeholder uses the same construction at 18% fill / 75% white stroke in light and 14% / 55% in dark.

### Named Rules
**The Borrowed Accent Rule.** The only chromatic colour on any surface is the user's Windows accent from the AccentPalette (AccentDark1 in light, AccentLight2 in dark). There is no WinControl brand colour.

**The Landing-Only Rule.** Accent fills mark where a window will land (hovered or selected zone, active drag zone) and nothing else. Hover on tiles, rows and menu items is a neutral wash, not accent.

## Typography

**Body Font:** Segoe UI (Windows 10 system face)
**Thai:** Leelawadee UI (switch family when the string contains Thai)

**Character:** The Windows system voice at system sizes; hierarchy comes from weight and the primary/secondary text colours, never from a display face.

### Hierarchy
- **Title** (600, 14px): the one heading per surface: "Snap layouts" on the picker, "Choose a window for this space" in Snap Assist.
- **Body** (400, 13px): menu items, Snap Assist window titles, button labels, the drag status pill.
- **Body Strong** (600, 13px): the tray menu's default item ("Open snap layouts", the Win32 default-item convention) and the zone name in the drag pill.
- **Caption** (400, 12px): secondary text: target window name, tile labels, hint row, menu shortcut column, "Space 2 of 2".
- **Keycap** (400, 11px, line-height 1): labels inside keycaps.

Long text truncates with an ellipsis on one line (window names, tile labels); nothing wraps except the picker's hint row.

### Named Rules
**The Two-Weight Rule.** Only 400 and 600 exist. Emphasis is 600 or secondary colour, never size jumps or italics.

## Layout

Surfaces are small, fixed-width panels positioned against the thing they act on:

- **Maximize-hover flyout** (394px wide, 6px padding): anchored just below and to the left of the hovered maximize button; a 4-column grid of layout tiles with a 2px gap, no header.
- **Picker** (584px wide, padding 14px top, 16px sides and bottom): centred on the monitor; title row (title left, target window name right, 10px below), a 4-column tile grid with a 4px gap, then a hint row 12px below a hairline divider (6px row gap, 16px column gap).
- **Snap Assist panel** (340px wide, padding 14px 8px 8px): centred inside the empty zone; heading block, rows with a 2px gap, footer right-aligned with an 8px gap above a hairline divider.
- **Tray menu** (316px wide, 4px padding): opens above the tray icon, right-aligned to it; 32px items, separators are 1px hairlines with 4px vertical margin.
- **Drag overlay**: zones fill the work area (taskbar excluded) using the configured zone gap and outer margin (8px default); the status pill is centred horizontally on the cursor, 24px below the top of the work area.

Layout tiles keep the monitor's aspect ratio (16:9 in the mockups; use the actual work-area ratio). Zones inside a tile are inset 1px (flyout) or 1.5px (picker) from each other and the tile edge. Spacing comes from the 2/4/6/8/12/16px scale.

## Elevation & Depth

Depth is a soft two-layer drop shadow under every floating surface plus a 1px hairline; surfaces themselves are flat solid colour. GDI+ has no blur primitive, so the shadow must be painted into the layered window's DIB margin (margin size per DPI is still open, see Do's and Don'ts).

### Shadow Vocabulary
- **Flyout** (`0 8px 24px rgba(0,0,0,0.20), 0 2px 6px rgba(0,0,0,0.10)`): maximize-hover flyout and Snap Assist panel; the default for any floating surface.
- **Picker** (`0 8px 24px rgba(0,0,0,0.18), 0 2px 6px rgba(0,0,0,0.10)`): the large centred picker, a touch lighter for its size.
- **Menu** (`0 8px 24px rgba(0,0,0,0.22), 0 2px 6px rgba(0,0,0,0.12)`): tray menu, a touch heavier against the dark taskbar.
- **Overlay pill** (`0 8px 24px rgba(0,0,0,0.20)`): the drag status pill.
- **Active drag zone** (`0 0 0 1px rgba(0,0,0,0.5), 0 8px 24px rgba(0,0,0,0.18)`): the resting outer ring plus a lift when the zone is targeted.

### Named Rules
**The Soft Shadow Rule.** Shadows are diffuse and offset downward only (y 2-8px, blur 6-24px, black at 10-22%). Never a hard or zero-blur offset shadow.

## Shapes

One corner family, nested from outer to inner: surfaces and drag zones 8px, layout tiles 6px, rows/menu items/buttons/keycaps 4px, zone miniatures 3px. Borders are always 1px hairlines, except the active drag zone (2px accent) and the keycap's 2px bottom edge, which gives it a pressed-key silhouette. Icons in the tray menu are 16px, 1px-stroke line drawings in `currentColor`; the submenu chevron is 12px.

## Components

### Layout Tile and Zone Miniature (signature)
A miniature of the monitor; each zone is a button.
- **Tile:** transparent at rest, 6px corners; hover or selected shows the hover wash. Picker tiles pad 8px 8px 6px and carry a label row 6px below (keycap with the layout number, then the name in caption); flyout tiles pad 6px with no label.
- **Zone:** zone fill with a 1px zone stroke, 3px corners. Hovered or selected: fill and stroke both become the accent fill.

### Keycap
Shortcut hints drawn as small keys.
- **Shape:** 4px corners, 1px keycap stroke with a 2px bottom edge, min-width 18px, height 18px, 0 4px padding (drag pill: 20px high, 0 6px padding).
- **Colour:** keycap face, secondary text, keycap type. Followed by a 6px gap and a caption label.

### Tray Menu
A custom-drawn Windows 11-style context menu replacing the stock Win32 menu.
- **Items:** 32px high, 4px corners, 0 12px 0 10px padding, 12px gap between the 16px icon column and the label; shortcut or current value right-aligned in caption secondary text with 16px left padding.
- **States:** hover wash; disabled uses disabled text for label and shortcut and shows no hover; checked items draw a 16px checkmark in the icon column; submenu items end in a 12px chevron.
- **Default item:** body strong.

### Snap Assist Panel
- **Rows:** 40px high, 4px corners, 0 8px padding, 12px gap: the window's real 20px icon, its title (body, truncated), and its number keycap. Hover/selected shows the hover wash.
- **Footer:** "Leave empty" standard button with its Esc keycap.

### Standard Button
- **Shape:** 4px corners, 32px high, 0 16px padding, 1px hairline border.
- **Colour:** button face and primary text; hover moves to the button hover face.

### Drag-to-Snap Overlay
- **Resting zone:** overlay zone fill, 1px white inner stroke, 1px dark outer ring, 8px corners.
- **Active zone:** accent tint fill, 2px accent-fill stroke, ring plus the active drag zone shadow.
- **Status pill:** flyout surface, overlay hairline, 8px corners, 8px 14px padding, 10px gap: "Release to snap to **zone**", a 1px x 16px divider, then the Esc keycap and "Cancel" in secondary text.

## Do's and Don'ts

### Do:
- **Do** read light/dark from `AppsUseLightTheme` and the accent from `AccentPalette` (AccentDark1 light, AccentLight2 dark) at startup and on `WM_SETTINGCHANGE`.
- **Do** scale every px value by the monitor's DPI scale.
- **Do** draw each window's real icon in Snap Assist (`WM_GETICON`, falling back to `GCLP_HICON`). The coloured squares with glyphs in the mockups are placeholders only.
- **Do** use Segoe UI, switching to Leelawadee UI for Thai strings.
- **Do** show a keycap next to every keyboard-reachable action, and keep every action reachable with the mouse alone.
- **Do** treat these as open and undesigned until specified: entrance motion (about 150ms fade/rise, skipped when `SPI_GETCLIENTAREAANIMATION` is off), high-contrast mode (`SPI_GETHIGHCONTRAST` switches to system colours), tray-menu access keys, the keyboard focus visual, painted-shadow DIB margin per DPI, and Thai text rendering.

### Don't:
- **Don't** add a WinControl brand colour, logo mark, or any colour other than the Windows accent.
- **Don't** fill hover states with the accent; accent is for the landing zone only.
- **Don't** name Segoe UI Variable as the font; Windows 10 does not ship it.
- **Don't** fake acrylic with blur or noise; the solid surface colours are the acrylic fallback.
- **Don't** bring back the dark navy panel, neon-blue zones, or tiny grey hint text this system replaces.
