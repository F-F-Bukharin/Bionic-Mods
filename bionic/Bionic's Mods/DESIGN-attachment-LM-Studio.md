# Attachment: LM Studio's design language

Companion to `DESIGN.md`. It covers what Bionic inherited from LM Studio and what it changed. It is paraphrased from public sources (listed at the end) and from what the installed Bionic bundle still carries. No LM Studio assets are copied. Facts that come from the bundle rather than from LM Studio's public material are marked **(bundle)**. Guesses are marked **(inference)**.

## 1. What LM Studio is, visually

LM Studio is a closed-source Electron desktop app for finding, downloading and running open models locally, with a chat UI and an OpenAI-compatible local server. Its visual identity is a **utilitarian developer tool**: a dense left navigation, a chat transcript in the middle, configuration in side panels, and a model loader as the central control. Its GitHub organization (`lmstudio-ai`) publishes SDKs (`lmstudio-js`, `lmstudio-python`), the `lms` CLI, `mlx-engine`, docs, localization and a bug tracker. There is **no public design system, component library, theme package or icon set**, so everything below comes from release posts, docs and the shipped code.

## 2. Evolution by version

| Era | Date | What changed visually |
|---|---|---|
| **0.2.x** (last: 0.2.31) | 2023 to mid-2024 | A single dark UI. 0.3.0 lists the light theme as new, so 0.2 was very likely dark-only **(inference)**. The core screens (model search via Hugging Face, chat, local server, My Models) already existed. I could not find a primary source with 0.2 screenshots or colors, and the Wayback Machine was not reachable from here. |
| **0.3.0** | 2024-08-22 | Described as completely refreshed. The original dark theme stays, and three themes are added: **Dark, Light, Sepia**, plus **System** (follows the OS). There is a new chat-settings sidebar, chats in nested folders, regeneration paging with arrows, drag-and-drop files, a live token count against context, a prompt-processing percentage, a choice of chat style and font size, and descriptive subtitles under every config parameter. A **mode switch at the bottom of the window** offers User, Power User and Developer, which progressively reveals load and inference parameters and dev features. |
| **0.3.x** | 2024 to 2025 | 0.3.17 (2025-06-25) adds **Solarized Dark** (Settings > General or Ctrl/⌘ K, T). It also adds a Chat Appearance setting for where generation stats appear, a "vignette" preview of thinking blocks, streamed tool-call arguments, a pop-out downloads window, and hides the "change role" and "insert" buttons by default (right-click Send to show them). Localization grows to 33 languages. |
| **0.4.0** | 2026-01-28 | The UI is rebuilt from the ground up for consistency. It adds **Split View** (drag chat tabs to either half; one tab per pane), primary navigation that can sit **top or left**, model search as a resizable modal (⌘/Ctrl+Shift+M), restyled chat messages, terminal colors, generation info, settings rows, Runtime, Downloads and Integrations, new Discover and My Models icons, and a Mac tray icon. The three modes collapse into one **Developer Mode** toggle in Settings. |
| **Bionic 1.x** | from 2026-07-16 | A new, separate agent app from the same company, described as LM Studio's next generation for agentic work. It uses Projects (Code / Work) with Sessions, inline diffs, checkpoints, in-app document previews, a local model library and a cloud model picker. Changelog UI work: an adaptive Mac icon and more consistent warning and success colors (1.1.8), cleaned-up message styling and image previews (1.1.10), refreshed sidebar styling, tighter field and heading spacing, and standardized model picker and checkboxes (1.2.1), back/forward between sessions (1.2.3), entrance animations for new messages and indicators (1.2.4), and icons unified across operating systems (1.2.6, the build installed here). |

## 3. Palette

LM Studio publishes no color values. The Bionic bundle still contains LM Studio's theme ids and the older token layer, which shows how LM Studio's themes are built **(bundle)**:

- **Theme ids:** `system`, `classic`, `lmlight` (Light), `lmsepia` (Sepia), `lmdark` (Dark), `black`, `solardark` (Solarized Dark), `tomorrownightblue`. The `lm` prefix marks the themes LM Studio introduced in 0.3.0. `classic` is most likely the original 0.2-era dark look **(inference)**.
- **Older token names**, set as inline custom properties on `<html>` from a generated swatch ramp (`--theme-swatch-shade-0…10`): surfaces `--background`, `--surface-0…4`, `--elevated`, `--glass`, `--modal`, `--tabstrip`; ink `--foreground`, `-subdued`, `-muted`, `-faint`; borders as one raw color plus alpha steps (`--border-raw` with faint, muted, subdued, contrast and strong alphas); accents in families with seven steps each (`--brand-*`, `--action-*`, `--neutral-*`: base, foreground, subdued, muted, faint, contrast, strong); and state colors `--active`, `--confirmation`, `--destructive`. Brand-specific slots include `--modelselect` (an indigo, 97 95 255).
- **Live values in the Black theme:** background 15 15 15, modal 30 30 30, foreground 243 243 243, action 43 127 255, destructive 251 44 54, border alpha 0.20.
- **Character:** a near-neutral gray or near-black canvas, one action blue, and an indigo or violet for model selection and branding. The named alternates (Sepia, Solarized, Tomorrow Night Blue) are classic editor schemes, which signals a developer audience.

## 4. Type

LM Studio names no fonts in its posts or docs. The bundle uses the platform **system stack** (`ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, …`) and a **system monospace** for code and terminal output, aliased to the OS mono on Mac. Chat font size is a user setting (0.3.0), which is unusual and shows that reading comfort is treated as a preference rather than fixed. There are no display fonts; hierarchy comes from size and ink.

## 5. Layout and component patterns

- **Navigation:** a primary nav for Chat, Developer, My Models and Discover (search), on the left or the top (0.4.0). Panels on narrow windows become overlays.
- **Model loader as hero control:** opened from the top of Chat (Ctrl/⌘+L). It holds load parameters (context length, GPU offload), auto-configured from hardware and savable per model. The model picker is visually distinct (its own `--modelselect` color).
- **Chat:** a ChatGPT-like transcript with chats in folders (+ or Ctrl/⌘+N; folders with Ctrl/⌘+Shift+N), a `•••` menu (duplicate, export to PDF, Markdown or text), branch and clone from a message, and notes. Generation stats are configurable.
- **Progressive disclosure:** first three modes (0.3), then one Developer Mode toggle (0.4). Advanced controls are hidden, not removed.
- **Config rows:** every parameter has a label, a descriptive subtitle and a checkbox that turns it on or off.
- **Tables:** My Models has columns you can show or hide from a right-click on the header, including Capabilities and Format (0.4.0).
- **Modals and menus** **(bundle)**: `rounded-md`, a muted hairline, a `--modal` fill and a soft large shadow (`0 7px 30px` at 40% in dark), plus Radix fade animations.

## 6. What Bionic inherited, and what it changed

**Inherited:**
- The Electron renderer and its build (the package is still named `lm-studio`), Tailwind utilities, Radix menus and popovers, and the GitHub-style `.markdown-body` for messages.
- The full theme list and ids (Classic, Light, Sepia, Dark, Black, Solarized Dark, Tomorrow Night Blue, System).
- The older token layer, which still drives menus (`bg-modal`, `border-border-muted`, `shadow-lmshadow-*`) and the markdown colors.
- The system-font, no-web-font approach and the one-blue action color (`--action` 43 127 255 equals Bionic's dark `--bio-primary`).

**Changed:**
- **A new token layer, `--bio-*`**, whose comment says it is flattened from Chromium-resolved colors "so Bionic no longer inherits" LM Studio variables. It is organized as backgrounds, sheets, ink, borders, primary, neutral, feedback (success, warning, danger, emphasis) and support (secondary, tertiary), each with muted and contrast twins, and versioned as palettes (Light v32, Dark v30).
- **A seeded recipe** (`bionic.defaults`) that derives a whole palette from a background, a foreground, a primary and a contrast knob using `color-mix(in oklab)` and OKLCH relative colors. This is groundwork for custom and generative themes.
- **Agent-first layout:** Projects and Sessions in the sidebar, session tabs in the title bar, a session board and widget cards, and a capsule composer with a squircle corner (`corner-shape: squircle`) instead of LM Studio's chat box with a model loader on top.
- **Softer, more Apple-like form:** a radius scale from 4 to 16px, frosted sheets (`backdrop-filter` 2-4px), and a two-part modal shadow with negative spread.
- **Feedback colors made consistent** (1.1.8) and a standardized model picker and checkboxes (1.2.1).
- **Dropped:** the user-visible chat font-size and chat-style controls could not be confirmed in Bionic **(not verified)**, and the bottom-of-window mode switch is gone.

## 7. Sources

LM Studio blog and changelog:
- https://lmstudio.ai/blog/lmstudio-v0.3.0 (0.3.0: themes, modes, chat features)
- https://lmstudio.ai/changelog/lmstudio/lmstudio-v0.3.17 (Solarized Dark, chat appearance)
- https://lmstudio.ai/blog/0.4.0 and https://lmstudio.ai/changelog/lmstudio/lmstudio-v0.4.0 (UI rebuild, Split View, Developer Mode)
- https://lmstudio.ai/blog/introducing-lm-studio-bionic (Bionic launch, 2026-07-16)
- https://lmstudio.ai/changelog (Bionic 1.1.8 to 1.2.6 UI entries)

LM Studio docs:
- https://lmstudio.ai/docs/bionic (Bionic as a separate app, Projects and Sessions)
- https://lmstudio.ai/docs/app/basics/chat.md (folders, split view, shortcuts)
- https://lmstudio.ai/docs/app/user-interface/modes (User / Power User / Developer, as quoted in search results)

LM Studio product page and code:
- https://lmstudio.ai and https://lmstudio.ai/bionic (current marketing: Bionic download, light demo imagery)
- https://github.com/orgs/lmstudio-ai/repositories (no design-system repo)

Third-party:
- Leanpub, "Introduction to Using the LM Studio Application" (tab names, Ctrl/⌘+L loader); search-result coverage from 9to5mac, AlternativeTo and others for the Bionic launch.

Bundle evidence:
- `C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\renderer\main_window.js` (theme ids, older tokens, `--bio-*` layer), as extracted to `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\design-doc\main_window.css`.

**Could not verify:** the 0.2.x colors and layout (no reachable primary source or archive), any official LM Studio font or brand color, and whether Bionic exposes LM Studio's chat font-size setting.
