---
version: 1
slug: "src-renderer-rs"
primary_target: "src/renderer.rs"
related_targets: ["src/tray.rs"]
---

Scope: all four snapping surfaces (Snap Layouts picker + maximize-hover flyout, Snap Assist, Drag-to-Snap overlay, tray menu). Mode: Operate.

Audience/job: everyday Windows 10 users snapping 2-4 windows mid-task, a second at a time, mouse first.
Constraints: GDI+ layered windows (no real acrylic/blur), per-monitor DPI, Latin + Thai text, tray menu becomes custom-drawn.
Pinned by user: feel native to Windows (canon path, played straight). Bar: Windows 11 Snap Layouts flyout, Windows 11 context menus, Windows 10 system flyouts.

## Direction contract

THESIS: WinControl should look like the Windows feature it restores, not a third-party skin. Refuses the dark navy custom panel with neon-blue zones and tiny grey hints.

OWN-WORLD: Windows Fluent on Win10: Segoe UI Variable/Segoe UI, solid acrylic-fallback surfaces (light #F9F9F9 / dark #2C2C2C), 8px corners, 1px hairline strokes, soft offset shadows, system accent (#0078D4 default) only for hover, selection and focus. Follows the Windows app light/dark setting.

STORY: user sees a familiar Windows flyout, knows instantly where the window will land, clicks once; shortcuts are visible but optional.

FIRST VIEWPORT: maximize-hover flyout directly under the window's maximize button: compact 4x2 grid of layout tiles, no header; the hovered zone fills with accent. Ctrl+Alt+Z opens the larger centered picker: title "Snap layouts", target window name, tiles with keycap numbers, readable hint row.

FORM: canon (Windows-native), user-pinned, not from the seed list. Signature move: layout tiles are miniatures of the monitor; the hovered zone fills with the user's own Windows accent exactly where the window will land, and each tile shows its number key. seed:9602504c08069ea3 (roll run; the user-pinned canon direction stands over it)

FINISH: unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance
