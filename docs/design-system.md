# Trigon Design System

Single source of truth in code: `Theme` in `apple/TrigonNative/App/Commands.swift`.
Every panel, dialog, bar, and overlay in `apple/TrigonNative/App/` must use only the tokens below. `DesignSystemTests` in `apple/TrigonNativeTests/AppearanceTests.swift` enforces this automatically on every `TrigonNativeTests` run and fails on raw font sizes, radii, spacing, padding, chrome colours, or animations outside `Theme`.

## 1. Type Scale (`Theme.TypeScale` / `Theme.font(_:weight:monospacedDigits:)`)

| Token | Size | Use |
| --- | ---: | --- |
| `.micro` | 8 pt | File-format pills (`STEP`, `PDF`) and ribbon disclosure chevrons |
| `.footnote` | 10 pt | Ribbon group captions (`CREATE`), small picker chevrons, compact markers |
| `.caption` | 11 pt | `SectionCaption`, helper descriptions, units, secondary figures |
| `.body` | 12 pt | Form labels, text fields, rows, pills, category chips, menus |
| `.title` | 13 pt | Panel/dialog headers, primary actions, key numeric readouts |
| `.heading` | 15 pt | App bar wordmark, modal sheet headers, medium tool glyphs |
| `.display` | 20 pt | View Cube face labels and large display titles |
| `.heroGlyph` | 42 pt | Empty-state and file-preview icons |

Numeric inputs and live readouts pass `monospacedDigits: true` so values never jitter as they update.

## 2. Spacing & Padding (`Theme.Space`)

| Token | Value | Use |
| --- | ---: | --- |
| `.none` | 0 pt | Flush chrome stacks with no gap |
| `.xxs` | 2 pt | Hairline gap between tightly coupled elements |
| `.xs` | 4 pt | Tight icon-to-label gaps, compact vertical pill padding |
| `.sm` | 6 pt | Field vertical padding, compact grid/button spacing |
| `.md` | 8 pt | Standard element spacing, inline horizontal padding |
| `.lg` | 10 pt | Panel row/section spacing, control horizontal padding |
| `.xl` | 12 pt | Bar horizontal padding, tree indentation step, generous gaps |
| `.panel` | 14 pt | Standard floating panel and dialog inner inset |
| `.xxl` | 16 pt | Modal sheet outer padding, wide capsule horizontal padding |

## 3. Corner Radii (`Theme.Radius`)

| Token | Value | Use |
| --- | ---: | --- |
| `.field` | 6 pt | Text fields, pick targets, inline badges |
| `.chip` (`Theme.chipRadius`) | 8 pt | Timeline chips, ribbon buttons, compact popovers |
| `.control` (`Theme.controlRadius`) | 10 pt | Segmented controls, toolbar pills, command ring buttons |
| `.pane` (`Theme.paneRadius`) | 16 pt | Floating panels, dialogs, Browser, default `.glassPane()` |
| `.pill` | 20 pt | Large floating pill overlays (`RayTraceBar`, opening pill, View Cube) |

## 4. Layout Dimensions (`Theme.Layout`)

| Token | Value | Use |
| --- | ---: | --- |
| `.panelWidth` (`Theme.panelWidth`) | 320 pt | Every right-hand panel and dialog |
| `.browserWidth` (`Theme.browserWidth`) | 264 pt | Left-hand Browser panel |
| `.macWindowControlsInset` | 72 pt | Leading clearance on macOS for traffic-light window controls |
| `.toastTopOffset` | 165 pt | Top clearance under app bar and ribbon for floating status banners |

## 5. Colours (`Theme`)

Neutral graphite and Liquid Glass in both Dark (default) and Light appearances, with a silver accent and a single muted red for destructive/error states:

- Surfaces & chrome: `graphite`, `bar`, `ribbon`, `panel`, `field`, `selected`, `border`, `knob`
- Ink & state: `text`, `dim`, `accent`, `ok`, `danger`
- Simulation legend: `scaleGradient` (5-stop blue → cyan → green → yellow → red)

## 6. Motion (`Theme.Motion`)

| Token | Curve | Use |
| --- | --- | --- |
| `.spring` (`Theme.spring`) | Spring `0.32 s / 0.86` | Panels, menus, selection, toggles |
| `.press` | Spring `0.20 s / 0.70` | Tactile press feedback on ribbon and bar buttons |
| `.quick` | Ease-out `0.15 s` | Subtle fades, scroll alignment, marker transitions |
| `.interactive` | Interactive spring `0.22 s / 0.86` | Drag tracking and keyboard lift |
| `.reduced` | Ease-in-out `0.15 s` | Reduce Motion fallback via `Theme.Motion.resolve(_:reduceMotion:)` |

## 7. Command Icons (`Theme.Icon` & `apple/icons/trigon_icons.py`)

Every command across the ribbon, app bar, navigation bar, selection bar, history bar, view cube, command ring, sketch tools, constraints, and panels uses Trigon's single `tg_*` monochrome vector family (`SCIcon`):

- **Geometry & optical size**: 64×64 viewBox normalised to a uniform centred `[4..60]` optical frame (compact solid shapes `[8..56]`, disclosure chevrons `[10..54]`) with zero clipping.
- **Canonical stroke weights**: every SVG stroke in the catalogue uses only `W = 2.6` (solid outlines, dots, construction dashes, interior rules), `SK = 4.4` (primary sketch, constraint, and bar strokes), `HALO = 7.6` (dark halo backing behind a `SK` stroke over solids), or `0` (borderless fills).
- **Light & Dark appearances**: every `tg_*.imageset` ships both Light (`<name>_light.svg`) and Dark (`<name>.svg`, `luminosity: dark`) vector variants so strokes and fills stay legible on both dark graphite and light glass chrome.
- **Optical size tokens (`Theme.Icon`)**:

| Token | Size | Use |
| --- | ---: | --- |
| `.disclosure` | 10 pt | Browser folder disclosure chevrons |
| `.tree` | 16 pt | Browser rows, empty-design pills, View Cube Home, History step controls |
| `.bar` | 18 pt | Application bar buttons (`Home`, `Undo`, `Redo`) |
| `.panel` | 20 pt | Right-hand panel and dialog header icons |
| `.tile` | 22 pt | Viewport tiles (`NavigationBar`, `SelectionBar`), timeline chips, constraints, command ring |
| `.ribbon` | 24 pt | Primary ribbon commands, sketch tools, and workspace switcher |

## 8. Panel Anatomy (`Chrome.swift`)

Every right-hand panel and command dialog uses the same four-part structure (`PanelPane`, enforced by `DesignSystemTests`):

1. **Header (`PanelHeader`)**: 20 pt vector icon, `.heading` semibold title, optional trailing `.caption` detail, and a 36×36 pt close target.
2. **Sections (`PanelSection`)**: small-caps `SectionCaption` (with optional 1 pt hairline divider above) grouping related controls.
3. **Fields (`PanelField`)**: aligned dim `.body` label on the left with the control filling the trailing column.
4. **Foot (`PanelFooter`)**: 1 pt hairline divider separating actions (`OK`/`Cancel`, `Solve`, `Run`, `Render Clip`, `PDF`/`DXF`, `Clear`) pinned cleanly at the bottom.
