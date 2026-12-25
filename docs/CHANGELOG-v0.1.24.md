# dbcanon v0.1.24

shadcn/ui Monochromatic Zinc Visual Overhaul, Collapsed SideRail Overflow Fix, Issues List Simplification & Uniform Overview Rhythm.

## Highlights

- **shadcn/ui Zinc/Slate Monochromatic Craft**: Refined Light (`#FAFAFA` / `#FFFFFF` / `#E4E4E7`) and Dark (`#09090B` / `#111114` / `#18181B`) tokens and core primitives (`Button`, `Badge`, `Well`, `Nav`, `Selected Row`) to calm, high-contrast monochromatic restraint — removing loud AI-style neon borders, glow shadows, and rainbow focus/active outlines. Accent color is reserved strictly for primary CTAs and subtle status dots.
- **Fixed Collapsed SideRail Horizontal Bleed**: Hid `.tree-search-wrap`, `.tree-layer-pills`, `.tree-scroll`, `.tree-section`, `.tree-empty`, and `.tree-funnel` when `.rail-collapsed` is active, and locked `overflow-x: hidden; min-width: 0; max-width: 100%` on expanded sidebar tree containers so long table names and coverage dots never spill onto the main workspace.
- **Issues List Cleanup**: Removed the useless `Select All on Page` (`全选本页`) header strip, hid batch checkboxes by default (accessible on demand via `⋯ More -> Batch Select`), and consolidated 4 conflicting `.triage-item.active` CSS rules into one crisp monochromatic shadcn/ui selected state (eliminating the clashing red left bar + green border).
- **Overview Uniform Spacing**: Removed duplicate `.overview-summary` blocks and zeroed stacked vertical margins on `.overview-summary`, `.ov-posture-card`, `.ov-layer-map`, `.ov-objects-card`, and secondary panels so every module shares a crisp uniform rhythm controlled cleanly by `.ov-page`.
- **Single-Home App Utility Toolbar**: Moved Settings, Light/Dark theme toggle, and Shortcuts (`?`) exclusively into the bottom-left `SideRail` footer (vertical icon stack when collapsed); removed duplicate `?`, theme, and settings controls from `TopBar` and `StatusBar` so `TopBar` keeps only workspace breadcrumb + `Scan` & `Export`.
- **Lightweight Collapsible AI Studio**: Replaced the heavy 3-column default layout with a centered (`max-width: 820px`), calm chat canvas where both `Sessions` and `Context` panels default collapsed and toggle open on demand.
