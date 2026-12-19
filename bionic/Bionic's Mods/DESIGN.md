---
name: Bionic (with Bionic's Mods)
description: LM Studio's desktop agent app, version 1.2.6+2 on this PC, plus the local mods layer (themes, glass, Images, Agents panel, pickers).
colors:
  # Bionic fixed Light palette (palette v32). Source: main_window.js, @layer bionic.mode-palettes
  light-background: "#FFFFFF"
  light-background-2: "#F3F3F3"
  light-background-3: "#E8E8E8"
  light-sheet: "rgba(15,15,15,0.03)"
  light-sheet-2: "rgba(15,15,15,0.05)"
  light-sheet-3: "rgba(15,15,15,0.09)"
  light-frosted-glass: "rgba(243,243,243,0.8)"
  light-foreground: "rgba(0,0,0,0.94)"
  light-foreground-2: "rgba(0,0,0,0.67)"
  light-foreground-3: "rgba(0,0,0,0.53)"
  light-foreground-4: "rgba(0,0,0,0.33)"
  light-border: "rgba(15,15,15,0.15)"
  light-border-muted: "rgba(15,15,15,0.09)"
  light-border-faint: "rgba(15,15,15,0.05)"
  light-primary: "#106AFD"
  light-primary-muted: "rgba(16,106,253,0.1)"
  light-primary-contrast: "#0F63E2"
  light-success: "#0A9D3A"
  light-warning: "#FF8A1F"
  light-danger: "#F41424"
  light-emphasis: "#B850E7"
  light-secondary: "#5042F3"
  light-tertiary: "#00A9AD"
  light-ring: "#106AFD"
  # Bionic fixed Dark palette (palette v30)
  dark-background: "#212121"
  dark-background-2: "#292929"
  dark-background-3: "#404040"
  dark-sheet: "rgba(243,243,243,0.03)"
  dark-sheet-2: "rgba(243,243,243,0.06)"
  dark-sheet-3: "rgba(243,243,243,0.1)"
  dark-frosted-glass: "rgba(64,64,64,0.8)"
  dark-foreground: "rgba(255,255,255,0.94)"
  dark-foreground-2: "rgba(255,255,255,0.67)"
  dark-foreground-3: "rgba(255,255,255,0.53)"
  dark-foreground-4: "rgba(255,255,255,0.37)"
  dark-border: "rgba(243,243,243,0.12)"
  dark-border-muted: "rgba(243,243,243,0.07)"
  dark-border-faint: "rgba(243,243,243,0.04)"
  dark-primary: "#2B7FFF"
  dark-primary-muted: "rgba(43,127,255,0.16)"
  dark-primary-contrast: "#65A3FF"
  dark-success: "#12A642"
  dark-warning: "#FF9330"
  dark-danger: "#F33340"
  dark-emphasis: "#C86BF3"
  dark-secondary: "#5C4FFB"
  dark-tertiary: "#16B9BD"
  dark-ring: "#A0A0A0"
  # "Black" theme (the one in use on this PC) overrides the dark backgrounds
  black-background: "#0F0F0F"
  black-background-2: "#1E1E1E"
  black-background-3: "#292929"
  # Mods layer (hard-coded; Tailwind zinc family + violet). Not --bio tokens.
  mod-panel: "#1C1C1C"
  mod-panel-deep: "#161616"
  mod-row: "#232323"
  mod-row-hover: "#2C2C2C"
  mod-border: "#333333"
  mod-divider: "#2A2A2A"
  mod-text: "#E4E4E7"
  mod-text-muted: "#A1A1AA"
  mod-text-faint: "#71717A"
  mod-violet: "#7C3AED"
  mod-violet-hover: "#8B5CF6"
  mod-lavender: "#C4B5FD"
  kit-amber: "#F5B301"
typography:
  body:
    fontFamily: "ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, Segoe UI, Roboto, Helvetica Neue, Arial, Noto Sans, sans-serif"
    fontSize: "16px"
    fontWeight: 400
    lineHeight: "24px"
  title:
    fontFamily: "{typography.body.fontFamily}"
    fontSize: "15px"
    fontWeight: 600
    lineHeight: 1.45
  ui:
    fontFamily: "{typography.body.fontFamily}"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: "19.5px"
  control:
    fontFamily: "{typography.body.fontFamily}"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: "20px"
  label:
    fontFamily: "{typography.body.fontFamily}"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: "16px"
  badge:
    fontFamily: "{typography.body.fontFamily}"
    fontSize: "11px"
    fontWeight: 400
    lineHeight: "13.2px"
  mono:
    fontFamily: "var(--bionic-system-mono, ui-monospace), SFMono-Regular, Menlo, Monaco, Consolas, Liberation Mono, Courier New, monospace"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.45
rounded:
  2xs: "4px"
  xs: "6px"
  sm: "8px"
  md: "10px"
  lg: "12px"
  xl: "14px"
  2xl: "16px"
  composer: "32px"
  full: "9999px"
spacing:
  hair: "2px"
  xs: "4px"
  sm: "6px"
  md: "8px"
  lg: "12px"
  xl: "16px"
  sidebar-width: "320px"
  title-bar: "42px"
  message-column: "730px"
  images-column: "880px"
components:
  sidebar-row:
    backgroundColor: "transparent"
    textColor: "{colors.dark-foreground-2}"
    typography: "{typography.ui}"
    rounded: "{rounded.sm}"
    padding: "4px 7px"
    height: "30px"
  sidebar-row-selected:
    backgroundColor: "{colors.dark-primary}"
    textColor: "#FFFFFF"
    typography: "{typography.ui}"
    rounded: "{rounded.sm}"
  sidebar-row-mod-selected:
    backgroundColor: "{colors.dark-sheet-3}"
    textColor: "{colors.dark-foreground}"
    rounded: "{rounded.sm}"
  tab-active:
    backgroundColor: "{colors.dark-background-2}"
    textColor: "{colors.dark-foreground}"
    typography: "{typography.label}"
    rounded: "{rounded.sm}"
    padding: "0 10px"
    height: "30px"
  tab-inactive:
    backgroundColor: "transparent"
    textColor: "{colors.dark-foreground-3}"
    typography: "{typography.label}"
    rounded: "{rounded.sm}"
    padding: "0 10px"
    height: "30px"
  top-bar-icon-button:
    backgroundColor: "transparent"
    textColor: "{colors.dark-foreground-3}"
    rounded: "{rounded.sm}"
    size: "26px"
  composer:
    backgroundColor: "{colors.dark-background-2}"
    textColor: "{colors.dark-foreground}"
    typography: "{typography.body}"
    rounded: "{rounded.composer}"
    width: "730px"
  composer-send:
    backgroundColor: "{colors.dark-primary}"
    textColor: "#FFFFFF"
    rounded: "{rounded.full}"
    size: "32px"
  chip-badge:
    backgroundColor: "{colors.dark-primary}"
    textColor: "#FFFFFF"
    typography: "{typography.badge}"
    rounded: "{rounded.xs}"
    padding: "0 8px"
    height: "24px"
  mod-popover:
    backgroundColor: "{colors.mod-panel}"
    textColor: "{colors.mod-text}"
    rounded: "{rounded.lg}"
  mod-ask-card:
    backgroundColor: "{colors.mod-panel}"
    textColor: "{colors.mod-text}"
    rounded: "{rounded.xl}"
    padding: "14px 16px 12px"
    width: "min(720px, 92vw)"
  mod-ask-option:
    backgroundColor: "{colors.mod-row}"
    textColor: "#F4F4F5"
    rounded: "{rounded.md}"
    padding: "9px 13px"
  mod-primary-button:
    backgroundColor: "{colors.mod-violet}"
    textColor: "#FFFFFF"
    rounded: "9px"
    padding: "6px 14px"
  agents-panel:
    backgroundColor: "{colors.mod-panel-deep}"
    textColor: "{colors.mod-text}"
    typography: "{typography.ui}"
    width: "660px"
  images-card:
    backgroundColor: "{colors.mod-panel}"
    rounded: "{rounded.xl}"
    padding: "10px"
  images-send:
    backgroundColor: "{colors.mod-violet}"
    textColor: "#FFFFFF"
    rounded: "{rounded.full}"
    size: "34px"
---

# Design System: Bionic (with Bionic's Mods)

Evidence for every value below: the shipped renderer (`C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\renderer\main_window.js`, CSS pulled out by script into `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\main_window.css`, 23,068 lines), computed styles read live over CDP from the running window, and the mod sources in this folder. Items are tagged **[Bionic]** (shipped by LM Studio) or **[Mod: file]** (ours). Screenshots, read-only captures of the live window:

- `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\01-agent-view-live.png`: full window, a light scene theme, Images page open.
- `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\02-night-reef-dark-live.png`: full window, the Night Reef dark scene behind glass.
- `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\03-sidebar-tabs-crop.png`: sidebar, tab strip and title bar over a light scene.
- `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\04-images-composer-crop.png`: the Images composer and its chips.

Note on lineage: Bionic is not a third-party fork. It is LM Studio's own agent app (announced 2026-07-16, a separate download from LM Studio). The installed build is `1.2.6+2` and its `package.json` still calls itself `lm-studio`. It shares LM Studio's Electron renderer and still carries LM Studio's older token layer under its own `--bio-*` layer. See `DESIGN-attachment-LM-Studio.md`.

## Overview

**Creative North Star: "The Quiet Workbench"**

Bionic is a work tool in **Operate** mode. The visitor is trying to get an agent to finish a task, so the chrome stays out of the way: a neutral gray sidebar, a hairline tab strip, one centered message column and a capsule composer pinned to the bottom. Color is spent on almost nothing: one blue for the current selection and the send action, and four feedback hues used as muted tints. Depth comes from tonal steps (background, background-2, background-3, translucent "sheets") far more than from shadows. Shadows appear only on things that float: modals, the session board and toasts.

Our mods add a second layer: **the Scene Window**. A theme paints an animated or still illustration behind the whole window, and Bionic's panels turn into glass over it. The rule that keeps both layers honest is that the scene is decoration and the text is the work. The engine measures each scene and raises panel opacity until text keeps WCAG AA. The scene must never cost the agent's GPU or the user's game its frame budget.

Archive styles (from `data\design-guide\`): Bionic itself sits in **Apple design language** (system font, `corner-shape: squircle` on the composer and modals, capsule send button, frosted sheets, concentric radii), close to **Notion-style minimalism** (gray hover rows, hairlines, almost no shadow, one accent blue). Its dark themes lean toward **Linear / Vercel dark SaaS** (hairline borders at 4-12% white, near-black canvas). The mods borrow **Glassmorphism** (tint plus backdrop blur over a picture, with its legibility caveats), **Retro-OS and pixel nostalgia** (the four Aseprite pixel scenes, `image-rendering: pixelated`, steps() sprite animation), and for the hard-coded mod panels the zinc-and-violet palette of **Linear / Vercel dark SaaS**.

**Key Characteristics:**
- Neutral surfaces, one accent: `--bio-primary` blue for selection and the primary action.
- Text hierarchy by opacity: foreground at 0.94, 0.67, 0.53, and 0.33 (light) or 0.37 (dark).
- Tonal elevation: background, then background-2 and background-3, then translucent sheets layered on top.
- Rounded but not bubbly: 8px on rows and tabs, 12-14px on cards, 32px squircle on the composer, full capsules for send and badges.
- System fonts only: no bundled UI web font.
- Mods: a scene layer at z-index -1 plus glass tiers. Text contrast is solved per theme, and animation is frame-capped.

## Colors

Every color is a space-separated RGB triplet with optional alpha (`--bio-primary: 16 106 253`), used as `rgb(var(--bio-x))`. Components read only the public `--bio-*` tokens. There are three cascade layers: `bionic.defaults` (a seeded recipe), `bionic.mode-palettes` (the fixed Light and Dark palettes) and `bionic.theme-overrides`. Named themes: System, Classic, Light (`lmlight`), Sepia (`lmsepia`), Dark (`lmdark`), Black, Solarized Dark (`solardark`), Tomorrow Night Blue. Body attributes: `body.bionic-ui[data-bionic-theme][data-bionic-palette-base="light"|"dark"]`, plus `.dark`.

### Primary
- **Signal Blue** (light `#106AFD`, dark `#2B7FFF`) **[Bionic]**: the selected session row, the composer send button, badges and the focus ring in light mode. Its text-safe twin, **primary-contrast** (light `#0F63E2`, dark `#65A3FF`), is used for links and blue text: 5.4:1 on white and 6.3:1 on `#212121`.
- **Seed Indigo** (`#4F39F6` light, `#615FFF` dark) **[Bionic]**: the seed of the experimental generative recipe (`--bio-seed-primary`). The fixed palettes override it, so it does not render today. It does survive in the old token layer as `--modelselect` (97 95 255).

### Secondary / Tertiary / Feedback [Bionic]
- **Secondary Violet** (`#5042F3` / `#5C4FFB`) and **Tertiary Cyan** (`#00A9AD` / `#16B9BD`): support hues, rarely used (13 `bg-bio-secondary` uses in the bundle).
- **Success** (`#0A9D3A` / `#12A642`), **Warning** (`#FF8A1F` / `#FF9330`), **Danger** (`#F41424` / `#F33340`), **Emphasis** (`#B850E7` / `#C86BF3`). Each has a `-muted` tint (alpha 0.07-0.17) for backgrounds and a `-contrast` shade for text. Feedback is drawn as a muted fill plus contrast text, not as saturated blocks.

### Neutral [Bionic]
- **Paper / Graphite** backgrounds: light `#FFFFFF` / `#F3F3F3` / `#E8E8E8`; dark `#212121` / `#292929` / `#404040`; Black theme `#0F0F0F` / `#1E1E1E` / `#292929` (the theme in use on this PC). Sepia is `#FDF7DA`, Classic `#14191D`, Solarized `#002B36`, Tomorrow Night Blue `#002451`.
- **Sheets** (foreground at 3%, 5-6% and 9-10%): hover and selection fills that work on any background. `sheet-2` is the default hover fill (122 uses), and `sheet-3` marks a selected row in mods.
- **Ink**: foreground at 0.94 for primary text, 0.67 for secondary, 0.53 for tertiary and icons, 0.33/0.37 for placeholders and disabled.
- **Hairlines**: `border` (0.15 light, 0.12 dark), `border-muted` (0.09 / 0.07), `border-faint` (0.05 / 0.04), `border-strong` (0.67 / 0.6).
- **Frosted glass** (native): `rgba(243,243,243,.8)` light or `rgba(64,64,64,.8)` dark, with a 2px blur (`-2`: 4px). Used for toasts and floating sheets.

### Mod colors [Mod]
- **Zinc ink** (`#E4E4E7` text, `#A1A1AA` muted, `#71717A` faint) on **Charcoal** (`#1C1C1C` panel, `#161616` Agents panel, `#232323` rows, `#333` borders): the hard-coded dark palette of kit's Agents panel, the ask_user card, the skill picker, the theme picker and the Images page.
- **Kit Violet** (`#7C3AED`, hover `#8B5CF6`, text `#C4B5FD`): the "current" and "send" color in mod UI and on the Images page. It is not Bionic's blue.
- **Kit Amber** (`#F5B301`): "working" status, progress bars and the panel resize grip. Plus status pills in green `#4ADE80`, blue `#93C5FD`, violet `#C4B5FD` and red `#F87171`, each on a 15% tint of itself.

### Named Rules
**The One Blue Rule.** Inside Bionic's own chrome, `--bio-primary` is the only saturated fill, and it is reserved for "selected" and "send". Everything else is neutral, or a muted feedback tint with contrast text.

**The Two Accents Truce.** Violet belongs to kit surfaces (the Agents panel, ask cards, pickers, Images). A mod that draws inside Bionic's own chrome (sidebar sections, menus, rows) uses `--bio-*` tokens so it follows every theme. Never put violet and blue on the same control.

**The Opacity Ink Rule.** Text levels come from foreground alpha, not new grays, so they stay correct on every background and over glass.

## Typography

**UI Font:** `ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, …` (Segoe UI on this Windows PC, SF Pro on Mac; Hiragino Sans is added for Japanese on Mac). **[Bionic]**
**Mono:** `var(--bionic-system-mono, ui-monospace), SFMono-Regular, Menlo, Monaco, Consolas, …`. The `Bionic System Mono` alias is registered on Mac only, so Windows falls through to Consolas. Mod feeds use `ui-monospace, Consolas, monospace`.

**Character:** a neo-grotesque system voice (archive 07: "neutral, product"). There is one family and the hierarchy comes from size and ink opacity, rarely weight. It works offline with nothing to download.

### Hierarchy (observed live)
- **Body** (400, 16px / 24px): transcript text and composer input. `.markdown-body` uses line-height 1.5.
- **Title** (600, 15px): page titles in mod surfaces (Images `#title`, Agents panel head, theme picker head). Bionic's own session title in the Images header renders at about 15px.
- **Control** (400, 14px / 20px): `text-sm` buttons, icon buttons and the ask card's question text.
- **UI** (400, 13px / 19.5px): sidebar rows, Settings, the Agents panel, Images sidebar rows and menu items.
- **Label** (400, 12px / 16px): tabs (`text-xs`), meta lines under images, notes, status pills and footers.
- **Badge** (400, 11px / 13.2px): small filled badges and stat captions. Uppercase only in the theme picker's section heads (12px, 600, +0.04em).
- The bundle also carries a long tail of arbitrary sizes (`text-[10px]` through `text-[56px]`). Treat them as one-offs, not scale steps.

### Named Rules
**The 12px Floor Rule.** Nothing a person must read goes under 12px. Eleven pixels is for badges and stat captions only (archive 07: absolute floor 12px).

**The Ink-not-Weight Rule.** Demote text by stepping to foreground-2 or -3, not by shrinking below the floor or adding weights. Use at most two weights per surface: 400, plus 600 for titles.

## Layout

- **Shell [Bionic]:** a left sidebar (320px live, resizable, `<aside class="panel-resize-pointer-events-target … bg-bio-background-2">`), a 42px title bar holding the tab strip (traffic-light area, back/forward, new-session icon, then tabs), and a main pane (`<main>`, `bg-bio-background`). The right panel is optional.
- **Message column [Bionic]:** `max-width: 730px`, `padding-inline: 12px`, centered. The composer stack shares that width and sits at the bottom with a 12px gap.
- **Sidebar rhythm [Bionic]:** section labels ("Projects", "Chats") in muted ink, rows at about 30px, 4px 7px padding, an 8px gap between icon and label, 12px outer gutter, Settings pinned to the bottom (28px).
- **Tabs [Bionic]:** 30px tall, minimum 92px wide, 0 10px padding, 4px side margin, 4px icon gap, separated by 1px hairlines.
- **Spacing scale:** Tailwind's 4px base. Live gaps are 2, 4, 6, 8 and 12px; 16px is the panel inset. Inside-group gaps (2-6px) stay smaller than between-group gaps (12-16px).
- **Mod overlays [Mod]:** the Images overlay matches the main pane's rect minus the 42px title bar. The Agents panel is fixed at `top: 42px; right: 0; width: 660px` (resizable by a 7px grip). The ask card centers over the composer (`bottom: 150px`, `min(720px, 92vw)`) and docks above it when it can find it.
- **Z-index ladder [Mod]:** backdrop -1 · Images overlay 45 · Agents panel 55 · Images menu 60 · ask card 70 · skill picker 80 · theme veil 90 / card 91 / toast 92. Keep new mod UI inside this ladder.
- **Responsive:** this is a desktop app. The composer has a compact mode (42px tall, 24px circle actions) for stacked drafts. The Images page drops its padding below 760px.

## Elevation & Depth

Tonal first. A surface is "higher" when it moves from `background` to `background-2` or `-3`, or gains a sheet tint. Shadows are for floating layers only.

### Shadow Vocabulary
- **Modal** [Bionic] (`--bio-modal-shadow`): light `0 22px 70px -24px rgba(0,0,0,.52), 0 8px 28px -16px rgba(0,0,0,.32)`; dark `0 24px 80px -22px rgba(0,0,0,.85), 0 8px 32px -18px rgba(0,0,0,.75)`. Used for dialogs, the floating session board and toasts.
- **Session board float** [Bionic]: a 0.5px hairline ring plus a pulled-in lift, `0 0 0 .5px rgb(0 0 0/.08), 0 12px 24px -12px rgb(0 0 0/.12), 0 1px 2px rgb(0 0 0/.03)`.
- **Composer** [Bionic]: `drop-shadow(0 0 8px rgba(0,0,0,.05))`, barely there.
- **Legacy menu** [Bionic, inherited from LM Studio]: `shadow-lmshadow-lg-dark`, `0 7px 30px rgba(0,0,0,.4)`.
- **Mod popover** [Mod]: `0 12px 40px rgba(0,0,0,.5)` on the skill and theme pickers, the ask card and the Images menu and popover. **Mod toast**: `0 8px 28px rgba(0,0,0,.45)`. **Agents panel**: `-8px 0 24px rgba(0,0,0,.35)`.

### Named Rules
**The Flat-at-Rest Rule.** Rows, tabs, cards and the transcript carry no shadow. A shadow means "this floats above the page and will go away".

**The Glass-Never-Stacks Rule [Mod].** Only one blurred layer may sit between the scene and any text. The engine clears inner fills (`INNER`) so glass does not double up.

## Shapes

- **Radius scale [Bionic]:** 4 / 6 / 8 / 10 / 12 / 14 / 16px and full (`--bio-radius-2xs` … `-2xl`, `-full`). The most used are `sm` 8px (rows, tabs, icon buttons) and `lg` 12px (cards and option rows).
- **Squircle [Bionic]:** the composer (32px) and modals use `corner-shape: squircle`, the Apple continuous corner. In browsers without support it falls back to a plain radius.
- **Capsules:** send buttons, badges, status pills and Images chips use full radius.
- **Concentric corners:** the session board's lift shadow is inset so its corners stay concentric with the tiles. Inner radius = outer radius minus padding.
- **Mod shapes [Mod]:** popovers and cards 12-14px, option rows 10px, buttons 8-9px. The Images user bubble uses `14px 14px 4px 14px`, the one deliberately "speech" corner.

## Components

### Sidebar rows [Bionic]
- **Shape:** 8px radius, about 30px tall, 4px 7px padding, 8px icon gap. Settings uses 7px radius and 28px height.
- **Default:** transparent, foreground-2 ink, 13px. **Hover:** sheet-2 fill. Transitions run 150ms on `cubic-bezier(.4,0,.2,1)`.
- **Selected:** a solid Signal Blue fill with white text (see screenshot 01). The project header shows bolder ink.
- **Mod rows [Mod: images.js]:** the Images section reuses Bionic's classes (`rounded-[8px] hover:bg-bio-sheet-2`) but marks selection with `bg-bio-sheet-3` plus full ink, not blue. A 18px cover thumbnail (4px radius) leads each row, and a "more" button (24px) appears on hover.

### Tabs [Bionic]
- 30px tall, 8px radius, 12px label, 4px icon gap. **Active:** `background-2` fill and full ink. **Inactive:** transparent with foreground-3 ink. Color-only transitions, 150ms.

### Title-bar icon buttons [Bionic]
- 26px square, 8px radius, foreground-3 icon, transparent 1px border. Our Agents button (`#kit-agents-btn`) copies Bionic's own button classes, so it matches exactly. Its states are open (`rgba(255,255,255,.08)` fill) and a 7px status dot (amber working, violet asking).

### Composer [Bionic]
- **Surface:** `bg-bio-composer-background`, a 1px `--bio-border` line, 32px squircle, `max-width: 730px`, about 102px tall with actions.
- **Primary action:** a 32px capsule in Signal Blue with a white icon; it widens with a label (200ms `cubic-bezier(0,0,.2,1)` on grid-template-columns).
- **Secondary actions:** a row of quiet chips (model, mode) at 6px gaps.
- **Compact mode:** when an inactive draft is stacked it drops to 42px tall with 24px circle actions and 14px icons, and stays expanded while a menu from it is open.

### Model chip and pickers
- **[Bionic]** The model picker is a quiet composer chip that opens a menu. Its sizing was standardized in 1.2.1 (from the changelog; not measured live).
- **[Mod: images.js]** Images filters non-chat models out of the chat model pickers. On the Images page the model picker is a native `<select>` (8px radius, panel fill, 1px border).

### Buttons
- **Filled [Bionic]:** primary fill, primary-foreground text, capsule or 8px radius. Inside a widget Card the first action is filled with foreground (black, or white in dark mode) and the rest are gray sheet pills. A tinted card fills its first button with the tint; yellow tints switch to dark text.
- **Ghost [Bionic]:** transparent with sheet-2 on hover. Most icon buttons work this way.
- **Mod buttons [Mod]:** outline buttons (`1px solid var(--b2)`, 8px radius, 12px text) that turn to an accent border on hover. The violet filled Send uses `#7C3AED`; Skip uses `#262626` with muted text.

### Menus, popovers, dialogs [Bionic]
- **Menus** still use LM Studio's older classes: `rounded-md border border-border-muted bg-modal text-foreground shadow-lmshadow-lg-dark`, min-width 8rem. They fade in and out with Radix `data-[state]` animations.
- **Dialogs** use `bg-bio-background-2`, a `border-bio-border-muted` hairline, `shadow-bio-modal` and a squircle corner.
- Under a theme, every `[role=menu|listbox|dialog|alertdialog]` and Radix popper becomes FLOAT glass (see Theme & Glass).

### Toasts [Bionic]
- `min-h-12`, 14px radius (`rounded-bio-xl`), a muted hairline, `bg-bio-sheet-frosted-glass`, the modal shadow, sliding in from the top (`slide-in-from-top-4`).
- **Mod toasts** sit bottom-center (theme picker at `bottom: 140px`, Images at `90px`), use a `#1C1C1C` or tinted panel and a 10px radius, and fade out on their own after 3.6s (theme picker).

### Widget cards and ask options [Bionic]
- Cards stay neutral and their tint shows only in the first button. Option rows are 9px 12px with a 12px radius, and their hover fill hangs into the card padding (`margin-inline: -12px`). The mark is a circle for one answer and a rounded square for several. Image options are cards whose edge is a shadow, so selecting one doesn't shift the layout.

### Agents panel [Mod: bionic_panel.js]
- A right-side drawer, 660px, `#161616`, with a `#2A2A2A` left hairline and 13px text. The header (15px bold) carries an amber tokens-per-second pill. Below it, three stat tiles (`#1F1F1F`, 8px radius) and agent cards (`#1C1C1C`, a `#262626` border, 10px radius, `#3A3A3A` on hover).
- Each card has a 22px avatar or number tile, the title in 600, a status pill (11px, capsule, 15% tint), a meta row, a 4px progress bar, a monospace action line, and italic thinking text clamped to 3 lines that opens into a `#151515` well (max 220px). Offline cards are grayscale at 45% opacity.

### ask_user question card [Mod: bionic_panel.js]
- A floating card, `min(720px, 92vw)`, max 55vh, 14px radius, `#1C1C1C`, a `#333` border, 14px text. Head: the kit logo (18px) plus the question in 600, with a step counter ("2/3") on the right. Options are full-width `#232323` rows, 10px radius, 9px 13px padding. The chosen option gets a violet border on a 14% violet fill. "Something else" is a dashed-border row in lavender text that opens an input in a `#151515` well. Footer: Cancel on the left, then Skip (gray) and Send (violet) on the right.

### Skill picker [Mod: skill-picker.js]
- Opens on "/" in the composer. A two-pane popover: a 250px list (7px 10px rows, 8px radius, `#2C2C2C` selected) and a description pane with a 600 title, plus a 12px footer of key hints. Driven by the keyboard (Up/Down, Enter/Tab, Esc).

### Theme picker [Mod: theme-picker.js]
- "/theme" in the composer opens a centered card over a 22% black veil. A grid of 148px+ tiles, each with a 16:10 preview (the scene's still), a 13px name and a "pixel"/"shader" tag. The current theme gets a violet border on a 14% violet fill and a check mark; the selected tile gets a gray border. Section heads split themes into light and dark windows. A list view swaps previews for one-line blurbs. A toast confirms the change.

## Do's and Don'ts

### Do:
- **Do** read colors only through `rgb(var(--bio-*))` in anything drawn inside Bionic's chrome, so all eight themes, the glass and the palette switch follow automatically (images.js does this for its sidebar section).
- **Do** step text by ink level (foreground, then -2, then -3). Use foreground-3 for text only at 14px and up, or on dark themes: on white it is 4.42:1 and fails AA for small text.
- **Do** use primary-contrast, not primary, for blue text and links.
- **Do** keep shadows for floating layers and use `--bio-modal-shadow` for anything modal.
- **Do** prefix mod ids and classes (`kit-`, `im-`, `sp-`, `tp-`), re-attach on a timer, and register any new floating mod surface in the engine's `FLOAT` or `DARKFLOAT` list so it becomes glass correctly.
- **Do** respect `prefers-reduced-motion` and the `bionicThemeMotion = still` setting in every animation (Bionic's own shimmer and backpass flash do).
- **Do** stay inside the mod z-index ladder (45-92).

### Don't:
- **Don't** put white text on dark-mode Signal Blue (`#2B7FFF`) at small sizes: it measures 3.76:1, below AA. This affects the selected sidebar row at 13px. Light-mode blue (`#106AFD`) passes at 4.66:1.
- **Don't** use foreground-4 (2.3:1 light, 3.4:1 dark) for anything a person must read. The sidebar section labels and the Images "Images" heading use it at 13px today: fix those, or accept them as decorative.
- **Don't** introduce a third accent. Blue is Bionic's and violet is kit's; no new purples, teals or gradients on controls.
- **Don't** hard-code light-on-dark colors in a mod that sits in Bionic's chrome. If a mod must be dark (Agents panel, pickers), list it in `DARKFLOAT` so the engine always gives it a dark tint, even under a light theme.
- **Don't** stack glass on glass, blur the main pane, or add a blur larger than 20px.
- **Don't** edit Bionic's own inputs or settings from a mod (README rule). The theme engine's palette switch is the one sanctioned exception, and it restores the attributes afterwards.
- **Don't** use fractional scaling or smoothing on pixel scenes.
- **Don't** ship any mod animation that runs while the window is hidden or unfocused.

## Theme Layer: Aurora (default) and Glass [Mod: theme-engine.js, theme-scenes.js, theme-pixel.js, theme-shaders.js, theme-picker.js]

**What it is.** 42 themes on this PC (counted 2026-12-12 by loading the theme files in a sandbox): 24 SVG scenes (8 light-window, 16 dark-window) and 18 WebGL2 shader scenes (9 light, 9 dark). Four of the SVG scenes are Aseprite pixel scenes at 480×270 (`theme-pixel.js`). The rest come from `theme-scenes.js`, ported from Claude Code's backdrop themes. The engine paints the scene into a shadow root on `<html>` (`#bionic-theme-backdrop`, `position: fixed; inset: 0; z-index: -1; contain: strict`), outside React, so redraws can't remove it. One stylesheet (`#bionic-theme-glass`) restyles Bionic's surfaces in one of two styles, chosen by `localStorage.bionicThemeStyle`:

- **Aurora** (default; any value except `'glass'`). Opaque slabs tinted from the scene, with no backdrop blur. See below.
- **Glass** (`'glass'`). The original see-through tiers, documented after Aurora and kept verbatim in the code.

After changing a style key, call `__bionicTheme.apply(__bionicTheme.current())` in the window to repaint.

### Aurora style (default) [theme-engine.js: "aurora" section]

**Idea.** Every panel is an opaque slab whose color comes from the scene. Nothing is blurred by default, so the scene stays sharp in the gutters and the only GPU work is the scene's own paint. This makes it cheaper than Glass: no `backdrop-filter` on any surface.

**Palette (solved per theme, once).**
1. The theme's still is rasterized once at 80×50. The engine takes its two dominant OKLab hues.
2. **Hue A** tints every slab and ink. A greyer scene gets greyer slabs, because tint chroma scales with the scene's chroma.
3. **Hue B** becomes the single accent if it is a real second color of the scene (bin weight ≥ 15% of A's, mean chroma ≥ 0.05). Otherwise the accent is a lighter hue A. The accent is used on the composer ring, the active-tab underline, panel edges and Send.
4. Inks are stepped until they keep **4.6:1** on every slab, assuming the worst case: a pure white (dark palette) or pure black (light palette) scene pixel bleeding through, plain or under a card fill or a selected-row tint. Accent labels keep **4.5:1**.
5. The solved palette is written as custom properties (`--bt-g1..g3`, `--bt-gd`, `--bt-acc`, `--bt-seam-a`, `--bt-op-*`) and overrides Bionic's `--bio-foreground*`, `--bio-primary*` and `--bio-ring`. Both a dark and a light palette are written, so Bionic's own light/dark switch keeps working.
6. Until the sample lands, a neutral palette is used (hue 262 dark, 140 light).

**Slabs, all unblurred (opacity dark / light):**

| Surface | Fill | Opacity |
|---|---|---|
| Sidebar `<aside>` | `--bt-g1` | 0.94 / 0.96 |
| Tab strip, chat sheet (a 760px column under the transcript), main pane on pages without a transcript | `--bt-g1` / `--bt-g2` | 0.97 / 0.98 |
| Composer, menus, popovers, dialogs | `--bt-g3` | 0.98 / 0.99 |
| Cards inside panes | `--bt-fill` | white 0.06 (dark) / white 0.6 (light) |
| Agents panel, kit and mod popups (hard-coded light text) | `--bt-gd`, the dark tint of hue A | 0.97-0.98 |
| Images overlay | a `--bt-g2` column 912px wide | opaque |

**Options.**
- `bionicThemeSidebarBlur = '12'` gives the sidebar alone a 12px blur, in motion mode only. Its opacity is then re-solved from 0.6 up, so the sidebar is never lighter (dark) or darker (light) than the unblurred slab over a pure bleed pixel, and the inks still hold. Unset or `'0'` means no blur.
- A **scene label** (the theme's name plus a pause/play button that flips `bionicThemeMotion`) sits next to Settings in Aurora only. It is re-attached every 2 s, and disabled while the OS asks for reduced motion.
- The Images page draws its own slabs inside its iframe, using the solved palette that the engine announces (`auroraTokens()`). `image-gen\ui\app.css` and `app.js` carry the matching rules.

**Inspect.** `__bionicTheme.__aurora()` returns the palettes in use, with an `audit` of the worst contrast ratios.

**Rollback.** The pre-Aurora copies of `theme-engine.js`, `theme-picker.js`, `images.js` and the Images UI files are in `C:\Users\Huntress\.lmstudio\archive\d5-aurora-pre-backup-2026-12-12\`. Setting `bionicThemeStyle = 'glass'` switches styles without touching any file.

### Glass style (`bionicThemeStyle = 'glass'`)

A theme sets only custom properties (`--bt-tint`, `--bt-op`, `--bt-veil`, `--bt-filter`, `--bt-float-filter`, `--bt-dark-tint`).

**Tiers, from see-through to solid:**

| Tier | Targets | Treatment |
|---|---|---|
| GLASS | sidebar `<aside>`, tab strip | tint at `--bt-op` (min 0.3) plus the theme's blur |
| VEIL | main pane `<main>` | tint at `--bt-veil` (min 0.12), **never blurred** |
| INNER | fills inside a pane that repeat its color | cleared, so glass never stacks |
| CARD | `-2`/`-3` boxes inside panes | tint at 0.18 |
| BAND | a `::before` down the transcript, `min(100%, 760px)` | tint 0.6 plus blur under the messages |
| CHAT | the composer | tint 0.6 |
| FLOAT | menus, listboxes, dialogs, Radix poppers, Images overlay and menu | tint 0.9, blur clamped to 12-20px |
| DARKFLOAT | Agents panel, ask card, skill and theme pickers | always the dark tint at 0.9 |

**Legibility rules (Glass style; rule 1 applies to both styles).**
1. **The window follows the scene.** A light-window theme switches Bionic to its Light palette and a dark one to Dark (Bionic's own `lmlight`/`lmdark` ids). The original attributes are restored on clear. `bionicThemeFollowWindow = off` opts out, and the tint then falls back to the palette's own background.
2. **Measured, not guessed.** Each scene's resting frame is rasterized once (480px "sharp" for the unblurred veil; scaled to 160px for the blurred glass). For each surface the engine takes the 160 worst pixels (brightest under a dark palette, darkest under a light one) and raises opacity in 0.02 steps until every one keeps 4.5:1 for the palette's text. On a dark palette the composite background must stay at luminance ≤ 0.145; on a light palette ≥ 0.21. Live example, Night Reef (`#0A1430` tint, 14px blur): glass 0.40, veil 0.38.
3. **Floors that never drop:** shell 0.3, chat band and composer 0.6 (blurred), cards 0.18, floats 0.9.
4. **Small text never sits directly on the scene.** It sits on GLASS, BAND, CHAT or FLOAT. The VEIL keeps the margins crisp, so put nothing readable there.
5. **Mod surfaces declare their polarity.** Hard-coded dark mods go in DARKFLOAT. Anything else uses `--bio-*` so it flips with the palette.

**GPU and CPU cost limits.**
- **Frame governor:** CSS scene animations are held paused and stepped by the engine at `bionicThemeFps` (default **15 fps**). The engine's own comment records 145-160% of a core and a saturated GPU 3D engine at 60fps before this cap. When last probed (before 2026-12-12) it was `native` on this PC, which removes the cap (U now: check `localStorage.bionicThemeFps` in the window). Keep it at 15 unless a measurement shows the GPU has headroom.
- **Shaders:** capped at 30fps (or `__bionicTheme.shaderFps`). Device pixel ratio is clamped to 1. Heavy scenes render at 0.5 scale (duck-pond, falling-sand, garden-beetles, semicolony, koi-pond, ripple-tank, sea-sparkle) or 0.75 (field-lines, star-chart). Buffers are capped at 2048px. Programs are deleted on stop. (Unverified live: when probed, `__bionicTheme.shaders` was empty even though theme-shaders.js had loaded, so shader themes may be falling back to their stills. Check this before tuning shader cost.)
- **Pause when away:** nothing animates while the window is hidden or unfocused. Shaders run only in motion mode with the window in front; otherwise the still shows.
- **Still mode** (`bionicThemeMotion = still`, or OS reduced motion) rasterizes the scene once to an `<img>`, after which it costs no style, layout or paint work.
- **Blur budget (Glass style; Aurora blurs nothing unless the sidebar option is on):** the theme's blur (0-14px seen) on two surfaces (sidebar and tab strip) and the transcript band. Floats blur 12-20px. The main pane is never blurred, because that would make it a backdrop root and blind the band's blur.
- **Cheapest good look:** the still mode of a light SVG scene with `blur: 0` (e.g. Plotter Tide) costs one rasterization and no per-frame work. This is the recommended default while gaming or running heavy local models.

**Pixel scenes [Mod: theme-pixel.js]:** one still PNG plus two or three sprite sheets stepped with CSS `steps()`, `image-rendering: pixelated`, `preserveAspectRatio="xMidYMid slice"`, and a reduced-motion rule that freezes the sprites. Sources are in `theme-pixel-src\`.

## Images Section [Mod: images.js + image-gen\ui\]

**In Bionic's sidebar (images.js).** An "Images" section under Chats, built from Bionic's own utility classes and `--bio-*` tokens: a 13px muted heading, a 24px "+" button, rows with an 18px cover thumbnail, a hover-only "more" button, a "Show more" row after 8 items, and an inline rename field (`sheet-2` fill, `--bio-border`). The context menu (`#im-menu`) uses `--bio-background`, a 10px radius and 13px items, with danger items in `#F87171`.

**The page (iframe at 127.0.0.1:7860).** It opens over the main pane below the title bar. Leaving it blanks the iframe so the server frees the GPU, which is a performance rule as much as a design one. The page has its own token set in `app.css`: `--bg #171717`, `--panel #1C1C1C`, `--tx #E4E4E7`, `--mut #A1A1AA`, accent `--ac #7C3AED` / `--ac2 #8B5CF6`, borders `#2A2A2A` / `#333`. Under a theme it switches to `html.glass` (and `.glass.light`), where panels become `rgb(var(--g) / var(--ga))` with `blur(var(--gb)) saturate(1.2)` and a light set darkens the ink and accent (`#6D28D9`).

**Patterns:**
- **Chat-shaped generation:** each turn pairs a right-aligned prompt bubble (violet-tinted, `14px 14px 4px 14px`, max `min(82%, 660px)`) with a result card (14px radius, 10px padding, width set from the media aspect ratio and 56vh).
- **Media frame:** a 10px radius with `object-fit: contain` on a dark well. The pending state is a 45° striped placeholder (12px bands) with a centered status, plus a 3px progress bar (an indeterminate 1.1s sweep, or measured width) and a stage line ("Loading models 825/825 … 21 s").
- **Meta line:** 12px muted, `model · size · steps · cfg · seed · time`, followed by outline action buttons (Copy prompt, Reuse settings, Use seed, Download).
- **Header:** an editable title (15px 600, border on hover), project and model `<select>`s, a "Share GPU with chat model" switch (30×18 track, 14px knob) and a status pill (dot: green ready, pulsing amber busy, gray stopped).
- **Composer:** a 14px-radius box with a violet focus border, the prompt textarea (max 38vh), a 28px "+" circle, pill chips (resolution · aspect as a split chip, duration · frames, steps), and a 34px round violet send that becomes a stop square while generating. Menus and popovers are 12-14px radius and use the `0 12px 40px` shadow.
- **Column:** `max-width: 880px`, wider than Bionic's 730px message column, to give images room.
- **Lightbox:** `rgba(0,0,0,.9)` full-screen, with zoom-in and zoom-out cursors.

**Known gaps (seen live):** in screenshots 01 and 03 the page shows its opaque dark set under a light glass shell (light sidebar, dark page). Glass mode or the light set didn't apply at that moment; the cause is unverified. The page also uses violet where Bionic uses blue (see The Two Accents Truce).

## Review Checklist

Run before shipping any Bionic mod or theme change. It adapts the archive's 15-point list (`08-color-and-layout.md`, Part 4) to this system.

1. **Tokens:** does every color in Bionic's chrome come from `--bio-*`? Are hard-coded colors confined to DARKFLOAT surfaces?
2. **One accent per surface:** blue in Bionic chrome and violet on kit surfaces, never both on one control.
3. **Text contrast:** 4.5:1 for body and labels. Check foreground-3 on light backgrounds and any white-on-blue in dark mode. Compute; don't eyeball.
4. **UI contrast:** focus rings, input borders and icons reach 3:1. Note that dark `--bio-border` on `#212121` is only 1.42:1, so a border alone can't carry a state.
5. **Over scenes:** check legibility over the brightest light scene and the busiest dark scene (`__bionicTheme.__glass()` shows the solved opacities). Small text sits only on GLASS, BAND, CHAT or FLOAT.
6. **Polarity:** switch Light, Dark and Black, plus one light and one dark theme. Does the mod flip, or is it in DARKFLOAT?
7. **Type:** 12px floor, 13px for UI rows, 16px for anything typed into. At most two weights.
8. **Spacing:** values come from the 4px scale (2/4/6/8/12/16). Gaps inside a group are smaller than gaps between groups.
9. **Radius:** 8px for rows and buttons, 12-14px for cards and popovers, full for capsules. No new radii.
10. **Depth:** shadows only on floating layers, one glass layer at most, no blur above 20px.
11. **States:** hover, visible focus (`--bio-ring`), active, disabled, loading, empty and error all exist. Keyboard paths work (the pickers use arrows, Enter and Esc).
12. **Motion:** 150ms `cubic-bezier(.4,0,.2,1)` for state changes. No animation runs while the window is hidden or unfocused. Reduced motion and `still` mode are honored.
13. **Cost:** measure GPU and CPU with the theme on, at 15fps and at native. Report total CPU across processes and the GPU 3D engine percentage. A heavier look needs a measured reason.
14. **Layering:** the z-index sits on the 45-92 ladder. New floats are registered in FLOAT or DARKFLOAT. The element survives a React redraw (re-attached on a timer).
15. **Look at it:** screenshot the real window in at least one light and one dark theme, then check for clipped text, overflow and console errors.
