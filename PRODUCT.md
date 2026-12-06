# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

<!-- Closest schema value. Actual platform: native Windows desktop (Win32 + GDI+ layered windows, Rust). Not a web app; there is no HTML at runtime. -->

## Users

Everyday Windows 10 users, mostly non-technical. They arrange two to four windows side by side (browser, mail, documents, chat) and should understand every surface without reading docs or learning shortcuts first.

## Product Purpose

WinControl brings Windows 11-style Snap Layouts to Windows 10: hover the maximize button, press Ctrl+Alt+Z, or Shift-drag a window to pick a zone and snap it. Success is a window snapped into place in one or two clicks, with no surprise about where it will land.

## Positioning

A single small native binary that adds Windows 11's snapping model to Windows 10, running quietly in the tray. It should feel like part of Windows, not like a third-party skin on top of it.

## Operating Context

- Surfaces: Snap Layouts picker (hotkey and maximize-button hover flyout), Drag-to-Snap zone overlay, Snap Assist window list, tray icon and right-click menu.
- Used mid-task, for a second at a time, on top of whatever the user is doing; overlays must not steal focus or linger.
- Multi-monitor and per-monitor DPI are normal; the taskbar work area is respected.
- Config lives in `%APPDATA%` as `config.json`, edited by hand from the tray menu.

## Capabilities and Constraints

- Rendering: GDI+ into ARGB DIBs shown with `UpdateLayeredWindow` (`src/renderer.rs`). No DirectComposition/WinUI; any acrylic or blur effect must be painted or faked.
- 7 built-in layouts plus user layouts from config; zone gap and outer margin configurable (default 8 px).
- Keyboard: Ctrl+Alt+Z picker, Ctrl+Alt+Left/Right halves, Ctrl+Alt+U undo, 1-7 + Enter and arrows inside the picker, 1-6 in Snap Assist.
- Text in Latin and Thai (Thai switches font family).
- Decided: the tray menu will be custom-drawn with the same renderer as the other surfaces (replacing the stock Win32 menu).
- Decided: every surface follows the Windows app light/dark setting and the Windows accent color.

## Brand Commitments

Name: WinControl. Feel native to Windows (user decision, 2026-12-05).

## Evidence on Hand

No screenshots, testimonials or usage data exist. Do not fabricate any.

## Product Principles

1. Native first: match how Windows itself looks and behaves before adding anything of our own.
2. Obvious at a glance: a first-time user knows what each zone does without a legend.
3. Out of the way: appear instantly, never steal focus, disappear the moment the job is done.
4. Keyboard is a bonus, not a requirement: every action works with the mouse alone; shortcuts are visible but never required.

## Accessibility & Inclusion

Text and essential UI meet WCAG AA contrast (4.5:1 text, 3:1 UI). Respect per-monitor DPI scaling.
