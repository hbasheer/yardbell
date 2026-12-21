---
name: Yardbell
description: One page for a developer's machines, agent sessions and app ports.
colors:
  app: "#f2f2f2"
  bg: "#ffffff"
  side: "#f2f2f2"
  rail: "#f2f2f2"
  col: "#fafafa"
  surface: "#ffffff"
  hover: "#f2f2f2"
  selected: "#ececec"
  ink: "#2a2a2a"
  ink-2: "#4a4a4a"
  muted: "#6b6b6b"
  line: "#e6e6e6"
  line-strong: "#cccccc"
  field-line: "#b5b5b5"
  brand: "#303030"
  brand-hover: "#1a1a1a"
  brand-ink: "#ffffff"
  accent: "#1f93ff"
  accent-soft: "#e0f0ff"
  accent-text: "#0e5399"
  ok: "#16a34a"
  ok-text: "#1b7a49"
  warn: "#d97706"
  warn-text: "#9a6200"
  bad: "#dc2626"
  bad-text: "#b23329"
  mem: "#8a8a8a"
  mem-track: "#ffffff"
  app-dark: "#121314"
  bg-dark: "#18191b"
  side-dark: "#121314"
  rail-dark: "#121314"
  col-dark: "#18191b"
  hover-dark: "#202124"
  selected-dark: "#26282b"
  ink-dark: "#dcdcdc"
  ink-2-dark: "#c4c4c4"
  muted-dark: "#8e9196"
  line-dark: "#27292c"
  line-strong-dark: "#2e3034"
  field-line-dark: "#4a4a4a"
  brand-dark: "#e3e3e3"
  brand-ink-dark: "#18191b"
  accent-soft-dark: "#0f2a44"
  accent-text-dark: "#7cc0ff"
  ok-dark: "#22c55e"
  ok-text-dark: "#5fd396"
  warn-dark: "#f59e0b"
  warn-text-dark: "#f5b955"
  bad-dark: "#ef4444"
  bad-text-dark: "#f07c73"
  mem-dark: "#8a8a8a"
  terminal: "#0a0a0b"
  terminal-bar: "#151718"
typography:
  headline:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "18px"
    fontWeight: 600
    lineHeight: 1.5
    letterSpacing: "-0.01em"
  title:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.5
  section:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "15px"
    fontWeight: 600
    lineHeight: 1.5
  body:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
    fontFeature: "\"cv11\", \"ss01\", \"tnum\""
  body-strong:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "14px"
    fontWeight: 550
    lineHeight: 1.5
  label:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "13px"
    fontWeight: 500
    lineHeight: 1
  caption:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.5
  mono:
    fontFamily: "Geist Mono Variable, Geist Mono, ui-monospace, SF Mono, Menlo, Consolas, monospace"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.5
  mono-block:
    fontFamily: "Geist Mono Variable, Geist Mono, ui-monospace, SF Mono, Menlo, Consolas, monospace"
    fontSize: "12.5px"
    fontWeight: 400
    lineHeight: 1.6
  row:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "13px"
    fontWeight: 400
    lineHeight: 1.5
  small:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "11.5px"
    fontWeight: 400
    lineHeight: 1.5
  group-label:
    fontFamily: "Geist Variable, Geist, system-ui, -apple-system, Segoe UI, Roboto, sans-serif"
    fontSize: "11px"
    fontWeight: 600
    lineHeight: 1.5
rounded:
  bar: "4px"
  control: "8px"
  container: "12px"
  overlay: "16px"
  pill: "999px"
spacing:
  hair: "2px"
  xs: "4px"
  sm: "6px"
  md: "8px"
  row: "10px"
  lg: "12px"
  cell: "14px"
  xl: "16px"
  2xl: "20px"
  3xl: "24px"
  4xl: "32px"
  page-end: "64px"
  row-h: "26px"
  row-h-touch: "44px"
  strip-h: "22px"
components:
  button:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    padding: "0 12px"
    height: "28px"
  button-hover:
    backgroundColor: "{colors.hover}"
  button-primary:
    backgroundColor: "{colors.brand}"
    textColor: "{colors.brand-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    padding: "0 12px"
    height: "28px"
  button-primary-hover:
    backgroundColor: "{colors.brand-hover}"
  button-quiet:
    textColor: "{colors.muted}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    padding: "0 12px"
    height: "28px"
  button-quiet-hover:
    backgroundColor: "{colors.hover}"
    textColor: "{colors.ink}"
  input:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.control}"
    padding: "0 10px"
    height: "32px"
  badge:
    textColor: "{colors.ink-2}"
    typography: "{typography.caption}"
    rounded: "{rounded.pill}"
    padding: "2px 8px"
  badge-busy:
    backgroundColor: "{colors.accent-soft}"
    textColor: "{colors.accent-text}"
    rounded: "{rounded.pill}"
    padding: "2px 8px"
  machine-item:
    textColor: "{colors.ink}"
    rounded: "{rounded.container}"
    padding: "8px"
  machine-item-hover:
    backgroundColor: "{colors.hover}"
  machine-item-selected:
    backgroundColor: "{colors.surface}"
  table-head:
    backgroundColor: "{colors.side}"
    textColor: "{colors.muted}"
    typography: "{typography.caption}"
    padding: "9px 14px"
  table-cell:
    typography: "{typography.body}"
    padding: "12px 14px"
  mem-bar:
    backgroundColor: "{colors.mem-track}"
    rounded: "{rounded.bar}"
    height: "6px"
  dialog:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.overlay}"
    padding: "20px"
    width: "min(440px, calc(100% - 32px))"
  toast:
    backgroundColor: "{colors.brand}"
    textColor: "{colors.brand-ink}"
    rounded: "{rounded.container}"
    padding: "10px 14px"
  tab:
    backgroundColor: "{colors.app}"
    textColor: "{colors.muted}"
    typography: "{typography.label}"
    padding: "0 12px"
    height: "36px"
  tab-hover:
    backgroundColor: "{colors.hover}"
    textColor: "{colors.ink-2}"
  tab-selected:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
  tab-selected-session:
    backgroundColor: "{colors.terminal-bar}"
    textColor: "{colors.ink-dark}"
---

# Design System: Yardbell

## Overview

**Creative North Star: "The Instrument Panel"**

Yardbell is a working instrument for one developer watching several machines. Its shell follows the Commslayer app (itself Polaris-like) so the two read as one family: a soft gray rail that the sidebar sits on flush, one white canvas that holds the page, near-black primary buttons with a bevel, and 28px controls with 8px corners. Craft comes from alignment, a tight type scale, complete states (connected, timed out, last known, outside tmux, tunnel down) and the memory bar drawn to scale, never from ornament.

Density is desk-dense and phone-honest. Work is grouped the way the user thinks about it: by machine. At 1440px a 256px sidebar on the gray rail holds the machine list, Claude usage, and the page menu (Dashboard, Workspace, Dispatch, Settings, theme, Log out); the main column is a white canvas with a 12px radius and a hairline ring, inset 8px from the window, and stacks one card per machine. The Workspace keeps the same rail and menu, with Dispatch docked beside its terminals. Under 760px the sidebar becomes a top bar with a horizontal machine strip, and the canvas goes flush. Light and dark follow the system preference; neither is secondary.

In October 2026 the product owner asked for this Commslayer-style shell, which replaces an earlier rejection of "cards on gray". Still rejected: anything playful or decorative (gradients, glows, mascots, motion for its own sake).

**Key Characteristics:**
- Gray rail (App) behind a white canvas (Paper); machine sections, peers and lists are cards with a hairline ring and a very soft stacked shadow.
- Primary actions are near-black (Brand) with a bevel; blue is for focus, links and the agents' share of memory.
- Green, amber and red carry state only, always paired with words.
- Geist for interface text with tabular numerals; Geist Mono for branches, ports and code. Terminals keep IBM Plex Mono so their character grid stays put.
- Light and dark are both first-class, switched by `prefers-color-scheme`.

## Colors

A neutral gray field (no blue cast), a near-black brand fill for primary actions, one blue for focus, links and agents, and a restrained semantic trio.

### Primary
- **Brand** (#303030 light, #e3e3e3 dark, text #ffffff / #18191b): primary buttons (New session, Start and open, Send, Log in), the toast and the wordmark's mark. Hover to #1a1a1a (light) or #ffffff (dark).
- **Signal Blue** (#1f93ff): focus outlines, switches when on, the agents' share inside the memory bar, checkbox accents.
- **Blue Wash** (#e0f0ff light, #0f2a44 dark) with **Blue Ink** (#0e5399 light, #7cc0ff dark): the Working badge and links in help text.

### Neutral
- **App** (#f2f2f2 light, #121314 dark): the rail. The page background, the sidebar (flush, no border), the tab bar, the login backdrop, the inside of segmented controls.
- **Paper** (#ffffff light, #18191b dark): the main canvas, cards, buttons, inputs, dialogs, the selected nav pill.
- **Side** and **Rail** (#f2f2f2 light, #121314 dark): card header rows, dialog footers, code blocks, tool steps in Dispatch, and the rail. **Column** (#fafafa light, #18191b dark): the list column beside the canvas.
- **Hover** (#f2f2f2 light, #202124 dark) on Paper, and **Rail Hover** (5% black, 6% white) on the rail.
- **Ink** (#2a2a2a / #dcdcdc), **Ink 2** (#4a4a4a / #c4c4c4), **Muted** (#6b6b6b / #8e9196): text tiers. **Selected** (#ececec / #26282b) marks the current row.
- **Rule** (#e6e6e6 / #27292c): dividers. **Strong Rule** (#cccccc / #2e3034): scrollbars and frames. **Field Line** (#b5b5b5 / #4a4a4a): input borders, darkening to Muted on hover.
- **Memory Gray** (#8a8a8a) on **Memory Track** (Paper): the non-agent share of used memory.
- **Terminal** (#0a0a0b) and **Terminal Bar** (#151718): the always-dark terminal page and the selected session tab.

### Semantic
- **Healthy Green** (#16a34a / #22c55e dark; text #1b7a49 / #5fd396): connected dots, running tunnels, completed checklist steps.
- **Caution Amber** (#d97706 / #f59e0b dark; text #9a6200 / #f5b955): ports whose app is not running, and a memory bar past the 85% rated line.
- **Fault Red** (#dc2626 / #ef4444 dark; text #b23329 / #f07c73): unreachable machines, tunnels down, failed steps, error text, the Stop button on hover.

Each semantic color has a fill value (dots, bars, tinted marks) and a darker text value tuned for contrast. Use the text value whenever the color sits on words.

### Named Rules
**The Brand Acts Rule.** Near-black means "the main action here". One per view region, placed last in its row.

**The One Blue Rule.** Blue means focus or an agent. Selection is grey (Selected fill, Strong Rule ring), never blue. It never fills a button or a section, and no second accent hue joins it.

**The State Has Words Rule.** A semantic color never appears alone: every dot or tinted bar is paired with text that names the state (SSH timeout, tunnel down, app not running).

## Typography

**Display Font:** none; the system has no display tier.
**Body Font:** Geist (with system-ui, Segoe UI, Roboto)
**Label/Mono Font:** Geist Mono (with ui-monospace, SF Mono, Menlo, Consolas). Terminals use IBM Plex Mono.

**Character:** Geist with tabular numerals for figures, so counts, GB figures and load averages align in columns. Geist Mono marks text that came from a machine: branch names, port numbers, commands.

### Hierarchy
- **Headline** (600, 18px, -0.01em): the page title in the main header ("Sessions" or a machine name).
- **Title** (600, 16px): dialog headings. The wordmark uses the same size at 650 weight with -0.01em tracking.
- **Section** (600, 14 to 15px): machine section titles on the dashboard and section headings on the settings and add machine pages.
- **Body** (400, 13px, 1.5): table cells, form inputs, step messages. Emphasis inside body uses 550 (machine names, folders, checklist labels) and 600 for ticket ids.
- **Label** (500, 13px): form labels, sidebar links, notes and toasts. Buttons are 500 at 12px.
- **Caption** (400 or 500, 12px): column headers, badges, connection status, memory text, counts.
- **Row** (400, 13px): list rows in the dense shell. **Small** (400, 11.5px): secondary text on a row. **Group label** (600, 11px, uppercase): group headers.
- **Mono** (400, 12px for branches; 12.5px for port numbers and code blocks at 1.6 line height).

### Named Rules
**The Machine Text Rule.** If the string came from a shell (branch, port, command, path in a code block), it is set in Geist Mono. Human labels and names stay in Geist.

**The Tabular Rule.** Numbers are always tabular: counts, memory figures, load, ports and timestamps carry `tabular-nums`. Names and paths stay proportional, because the tabular feature also widens hyphens ("mac-mini", "ENG-158").

## Layout

Every signed-in page shares one shell: a sticky sidebar on the App rail, 256px by default and the same width on every page: its right edge drags it from 220 to 480px, and it folds to a 60px icon rail and a fluid main column (`minmax(0, 1fr)`). The main column is a Paper canvas inset 8px from the top, right and bottom, with a 12px radius and the card ring, padded 20px top, 32px sides, 64px bottom. The main header is a row at least 36px tall: title, "Updated" time, a flexible spacer, then actions with the page's one Brand button last (on the dashboard: Refresh as a 28px icon button, Add machine, New session). Below it the dashboard has a toolbar row 16px above the sections: a 340px search field (16px icon inside, a `/` key hint that hides on focus or once typed) and an All / Working / Idle segmented control with counts. The dashboard stacks machine cards 16px apart; settings and add machine put their sections in a 760px column with 32px between sections. Login centers a 360px panel on the App rail.

Spacing is a small, mostly even rhythm: 2, 4, 6, 8, 10, 12, 14, 16, 20, 24, 32, 64px. Table cells use 12px by 14 to 16px; list rows use 10px by 14px; gaps inside controls are 6 to 8px. Dense list rows are 26px tall on desktop (`--row-h`) and at least 44px on phones (`--row-h-touch`); the status strip is 22px (`--strip-h`).

At 760px and below: the sidebar becomes a non-sticky header with the wordmark and compact Settings and Log out at top right, and on the dashboard a horizontally scrolling strip of 34px machine pills (All, each machine with dot and count, Add machine). The canvas goes flush with no radius or ring. Machine section headers stack the memory block under the name. Session rows put folder and status on top, branch and agent on their own lines, ports and actions full width with a wide Open and a compact Stop beside it. Two-column forms collapse to one. Safe-area insets are respected at top and bottom.

The Workspace (see Workspace and Dispatch) fills the window: the same sidebar, then Dispatch, then the tabs and panes.

## Elevation & Depth

Low and quiet. The canvas and in-flow cards sit on a hairline ring with a barely visible stacked shadow; controls carry an inset bevel; only overlays float.

### Shadow Vocabulary
- **Card** (`0 0 0 1px rgb(0 0 0 / 0.07), 0 1px 1px -0.5px rgb(0 0 0 / 0.03), 0 5px 5px -2.5px rgb(0 0 0 / 0.03)`; dark: a 1px #2c3033 ring only): the main canvas, machine sections, peers, lists, panels, tool steps.
- **Pill** (`0 0 0 1px rgb(0 0 0 / 0.06), 0 1px 0 rgb(0 0 0 / 0.07)`): the selected nav item, segmented button and conversation.
- **Button bevel** (`inset 0 -1px 0 #b5b5b5, inset 0 0 0 1px rgb(0 0 0 / 0.1)`; pressed adds `inset 0 2px 1px rgb(26 26 26 / 0.2)`; dark: a 1px #3d4246 inset ring): default buttons. Brand buttons have their own darker bevel with a light top highlight.
- **Popover** (`0 0 0 1px rgb(0 0 0 / 0.06), 0 8px 16px -4px rgb(26 26 26 / 0.22)`): menus and dialogs, over a backdrop of `rgb(0 0 0 / 0.4)`.

### Named Rules
**The Hairline Rule.** In-flow surfaces are separated by a 1px ring, never by a heavy shadow. If a shadow is visible at a glance, it belongs to something floating.

## Shapes

Corners scale with the size of the thing. Controls (buttons, inputs, nav items, menu items, conversation rows) use 8px; cards and the canvas use 12px; dialogs use 16px. Pills (counts, badges) are fully round, as are status dots (8px) and checklist marks (20px). The memory bar is an 8px track with 4px ends.

Input borders are 1px Field Line. Focus is a 2px Signal Blue outline (offset 2px on buttons and links, drawn inside the border on inputs).

## Components

### Buttons
Compact and bevelled; the Brand button is the only filled one in a region.
- **Shape:** 8px radius, 28px tall, 12px horizontal padding, 12.5px/500 text, 6px gap for a leading 16px icon.
- **Default:** Paper fill with the button bevel, Ink text. Hover fills Hover; pressed sinks with the inner shadow.
- **Primary:** Brand fill with its bevel, Brand Ink text; hover to Brand Hover.
- **Quiet:** transparent with Muted text for low-stakes or destructive-but-recoverable actions (Stop, Forget); hover fills Rail Hover and raises text to Ink. The danger variant turns its text Fault Red on hover only.
- **Wide:** full width at 36px for single-action forms (login).
- **Transitions:** background, color and shadow at 120ms ease-out. Disabled drops to 55% opacity with a progress cursor.

### Chips (badges and counts)
- **Style:** 12px/500 text in a pill with a 1px Rule border, Ink 2 text, 2px by 8px padding.
- **State:** Working is a Blue Wash pill with Blue Ink text and a 6px pulsing dot (1.6s, disabled under reduced motion). Idle, Outside tmux and Last known are plain outline pills. Error (an idle agent whose last turn ended on an error) is a Fault Red tinted pill with the error line in its tooltip. The header count is a muted 13px outline pill.

- **Agent mode:** in an AI project a session row, a run and the project header carry an **AI** or **You** chip, 10px/500 in a 16px-tall 4px-radius box like the sidebar's **primary** chip. **AI** is Sky tinted (a 10% wash, a 40% border, Sky 700 text, Sky 300 in dark), **You** is the plain Ink 2 outline. Its tooltip says who has it ("The AI follows this. Typing in it makes it yours.", with "Your line: ..." when there is one). The desktop tray adds " · AI" or " · You" after a session's label. While the AI is paused, an amber banner sits under the red stop banner: a 16px pause icon, "The AI is paused since 10:42." in bold and the rest of the sentence, and an outline **Resume the AI** button. The phone draws the same banner as a bordered card like its stop banner, in Caution Amber.

### Cards / Containers
- **Corner Style:** 12px; 8px for nested lists inside a card.
- **Background:** Paper; header rows and code blocks use Side.
- **Shadow Strategy:** the Card ring (see Elevation & Depth).
- **Internal Padding:** 12px by 16px headers, 12px by 14px rows, 20px panels, 20px dialogs.

### Inputs / Fields
- **Style:** 36px tall, 10px horizontal padding, 1px Strong Rule border, 6px radius, Paper fill, 14px Geist. Labels sit above at 13px/500 Ink 2 with a 6px gap; fields stack 14px apart.
- **Focus:** border turns Signal Blue, outline flush (offset 0).
- **Checkboxes:** 16px, tinted with the accent; the label runs inline at 400 weight.
- **Error:** a 13px Fault Red text line below the form, reserved at one line height so the layout does not jump.

### Navigation
- **Sidebar:** flush on the App rail with no border, the same on every signed-in page. Wordmark, a muted "n of m connected" summary and the fold button; a 12px muted "Machines" label, the machine items and a muted "+ Add machine"; the Claude usage card; then, above a hairline, the VPN line and the page menu: **Now** first (bell icon, with an amber count while anything waits for you), then **Dashboard** (home icon, always second, so the way back is in the same place on every page), Workspace, Dispatch, Settings, the theme switch and Log out. The current page's link is a white pill with the Pill shadow. Pages without the sidebar (Settings, Add machine, Dispatch on a phone) also keep a "Dashboard" back link with the home icon above their title.
- **Nav item:** 28px, 4px by 8px, 8px radius, 500 weight Ink 2. State dot (green connected, amber memory past the rated line, red down, with the state word for screen readers and in the tooltip), name, running-session count right-aligned and muted. Hover fills Rail Hover; selected is the white pill. "All machines" has no dot. On the dashboard a click filters in place and updates `?machine=`; on other pages it links to the filtered dashboard.
- **Phone:** the sidebar collapses into a header; page links and machine items become pills in scrolling rows.

### Memory Bar (signature)
The answer to "where is there room" without reading. It sits in the right column (up to 320px) of each machine section header, so every machine's bar lines up. An 8px bar on Memory Track with a 1px Strong Rule inset, drawn to that machine's total RAM: the agents' share fills from the left in Signal Blue, the rest of used memory in Memory Gray. Past the rated line (85%) the used fill and the "% used" figure turn Caution Amber, past 95% Fault Red. Above the bar, "**63% used** of 15.4 GB"; below it a 12px legend with keyed squares and units: "Agents 1.2 GB · Your other processes 2.1 GB · Other accounts 6.3 GB · Free 5.7 GB". The bar always covers the whole machine. On a machine shared with other people, a 12px Muted line under the legend lists the accounts using the most memory (up to six, figures in Ink 2, yours in Ink at 600 and marked "(you)"; a rootless container counts toward the account that owns it, with that share in the tooltip), and when your account has its own memory limit another line reads "Your account's limit: **5.8 of 48 GB**, 12%", its figures turning Caution Amber past 85% and Fault Red past 95%. A machine that is down shows no bar; its header line says why and when it was last seen.

### Machine Sections
The main view: one 12px card per machine with the Card ring, ordered down first, then memory-hot, then the rest in config order, 16px apart. No column headers and no Machine column; the section is the machine.
- **Header** (Side, 12px by 16px, 1px bottom rule): left, a 22px fold chevron (pointing down when open, right when folded; folded sections keep only the header, remembered per machine; replaced by an empty spacer while searching), the state dot, the machine name (14px/600), a muted "n sessions" count while up, and below it the connection line (12px Muted, Fault Red with the reason and last-seen time when down; a down section's ring tints red). Middle, the memory block (see Memory Bar). Right, quiet 28px icon buttons with tooltips: **+** New session here and the terminal glyph Open a shell (only while up), and **⋯** which opens the machine menu.
- **Session row** (12px by 14px, 1px rules between rows): a grid that lines up across sections: session, a 104px status column, a ports column (dropped when no visible session has ports), and right-aligned actions. Line one: folder at 550 and the ticket chip (12px/600 Ink, 1px Strong Rule border, 4px radius). Line two in 12px Muted: the branch in mono and the agent's label, joined by a "·". Status is the Working or Idle chip ("Last known" for stale rows, which dim). Ports list one line per service: state dot, service in Ink 2, mono port (linked with an external icon when tunnelled), state word in the matching text color. Actions: Open (default with a terminal icon), optional Terminal app, and a quiet Stop that appears on row hover or focus with a fine pointer and is always visible on touch. The whole row opens the terminal; hover fills Hover; the keyboard row (j/k) fills Selected with a 1px Strong Rule ring.
- **Empty:** "No open sessions" with a quiet Start one button that preselects the machine; a down machine says its sessions reappear when it reconnects.
- **Footer** (1px top rule, 4px by 6px): toggles for "n outside tmux" and "n ended", 30px tall, 12.5px/500 Muted with the count at 600 Ink 2 and a 14px chevron that turns 90 degrees when open (160ms ease-out). Each opens a panel on a light Side wash: outside tmux shows a one-sentence help line (one Blue Ink link) and a bordered list of rows with **Move to tmux** (a Working chip only when busy); ended shows rows with Resume and a quiet Forget. Open state is remembered per machine and per browser.

### Board
The dashboard's other layout, picked by a two-button Segmented Control (Machines, Board) at the right end of the toolbar, which stretches to its own full-width row on a phone. Five lanes in a fixed order: Needs you, Working, In review, Ready to merge, Idle. Each lane is a 12px card on the Side wash with the Card ring: a 13px/600 Ink head row (10px by 12px, 1px bottom rule) with a 6px state dot (Caution Amber for Needs you, Healthy Green for Working and Ready to merge, Strong Rule for the rest), the lane name and a muted tabular count at the right; then the session cards 8px apart inside 8px padding, or a 13px Muted "None". A session card is Paper with a 1px Rule and an 8px radius, 10px by 12px: folder at 550 and the ticket chip, the branch in mono, a line with the pull request badge and setup flag, and a 12px Muted foot with "machine · agent" on the left and the status chip on the right. It opens like a session row, with the same Hover fill and grey keyboard ring, and on touch the whole card is the target since it has no other buttons. The lanes sit side by side once the canvas is at least 820px wide (a container query, so the sidebar's width counts) and stack in one column below that, so the page never scrolls sideways.

### Menu
A fixed popover under its trigger, right-aligned to it and kept 8px inside the viewport: 200px minimum, 4px padding, 12px radius, Paper, and the Popover shadow (it floats). Items are 30px rows of 13px/500 Ink with an 8px radius and a Hover fill on hover or focus; a destructive item uses Fault Red text. Arrow keys move between items, Esc closes and returns focus to the trigger, an outside click closes it. The machine menu holds Machine settings (links to that machine's form on Settings), Copy ssh command and Remove machine… (the last two only for machines other than the host; Remove asks first).

### Segmented Control
An App-filled track with 2px padding and 8px radius. Buttons are 28px, 13px/500 Muted with a tabular count; the pressed one is a white pill with the Pill shadow and Ink text. On a phone it spans the width in three equal parts at 34px.

### Setup Checklist
Add machine steps are a list of 20px round marks with 12px icons: Hover while pending (spinning icon at 0.9s linear while working), green tint (16%) with a check on success, red tint (14%) with a cross on failure. Label at 550, message in Muted, and any follow-up commands in a Side code block.

### Icons
Inline SVG on a 16px box, no fill, `currentColor` stroke at 1.6, round caps and joins. Smaller contexts (port links 13px, checklist marks 12px at stroke 2) scale the same drawing.

### Terminal
The terminal page draws its own light or dark theme (Settings, Appearance): a slim bar with a **Dashboard** button (home icon) first, the session name and a Copy text button; xterm.js fills the rest, and on coarse pointers or a phone width a key bar sits under it: one sideways-scrolling row of 40px keys (Term Raise, 8px radius, a 1px Term Edge ring, 13px/500 Geist, symbols in 16px Geist Mono) that fades out at its right edge before a fixed **⋯** button. Sticky Ctrl, Alt and Shift show armed as an Accent tint with a 1.5px Accent ring and locked as an Accent fill with a 14px by 2px bar under the name. **⋯** opens More keys, a sheet that rises from the bar (14px top corners, Term Bar, a soft upward shadow) with a grid of extra keys, the text size, Select text and Copy text, and an Edit bar list of 44px rows (checkbox, key chip, name, earlier and later buttons). Selecting on the terminal shows Accent handles (a 14px dot under a 2px stem the height of a row) and a Surface menu (Copy, Select all, Paste, close) above the selection. While the on-screen keyboard is up the bar sits on it and the grid slides up inside its frame rather than resizing. Inside a Workspace pane the page drops its bar and the pane head takes its place.

### Tab Bar
The desktop app's one row above the content: 36px tall, full width, on Rail with a 1px Rule along the bottom, light or dark with the system. Tabs are 13px/500, at most 220px wide each, and share the width as more open, never wrapping; a 1px Rule separates them, and a long name ends in an ellipsis with the full name in the tooltip. Dashboard comes first and keeps its natural width; session tabs read "folder · machine". An inactive tab is Muted Slate; hover fills Hover Slate and raises the text to Ink 2. The selected tab has no bottom rule and a 2px Ink top edge (the bar's own text color on a session tab), so it joins the page below it and stays marked in both themes: the Dashboard tab is Paper with Ink text, and a session tab takes the terminal's fixed top bar colors in either theme (#0f1012 fill, #ededef text), since the terminal page is always dark. A selected session tab keeps at least 112px so its name stays readable. Session tabs end in a 20px close button (a 12px cross, 6px radius, Rule fill on hover, #2e3137 on the dark selected tab) that shows on the selected tab, on hover and on keyboard focus, and otherwise keeps its space so names do not shift; an inactive tab narrower than 96px gives that space to its name. A click selects; the close button or a middle click closes. Overflowing names are clipped to their tab. No shadow.

### Workspace and Dispatch
The Workspace fills the window with three columns: the sidebar (the shared sidebar width, folding to the 60px rail) holding the session tree and the page menu, a Dispatch panel, and the tab row with its panes taking the rest. In the tree each machine is a 28px fold button (chevron, monitor glyph, name, session count) that hides its folders and sessions, remembered per browser; long names end in an ellipsis and the tree only scrolls vertically. The tab row never wraps. Tabs are 140 to 220px wide and a long name ends in an ellipsis, with the full name in the tooltip. When they do not fit, the row scrolls sideways (a vertical wheel scrolls it too, with no visible scrollbar), a 24px fade marks each edge that has tabs behind it, and a quiet 28px chevron button before **+** opens the Menu listing every tab with its state dot and word, the current one at 600. The current tab always scrolls into view, clear of the fades. Dispatch is 380px wide by default (300 to 640px from its right edge, remembered) on Paper with a 1px Rule on its right edge, open unless it was closed. It is the regular Dispatch page in an embedded mode: no sidebar or back link, a 15px "Dispatch" title with Settings and a Hide button, its conversations and tasks, and the composer pinned to the panel's bottom while the conversation scrolls above it. The speech bubble button at the start of the tab row shows and hides it, with a white pill when pressed. **Dispatch** in the sidebar menu always opens the full Dispatch page, and is marked current only there. Sessions Dispatch links to open as Workspace panes; other links open in the whole window. On a phone the panel is not shown and Dispatch opens as its own page. The panel never calls `focus()` while it does not have focus, so typing in a terminal is not interrupted. Resize edges are 8px wide with a 2px accent line on hover, focus or drag, and take arrow keys and a double-click to reset. A tab's panes sit in an even grid, rebuilt whenever a pane arrives or leaves; a pane head shows a grab cursor when the tab has more than one, dragging it dims the pane to 65%, marks the pane under the pointer with the accent ring, and dropping swaps the two in place.

### Review Cards
A Dispatch step card (Paper, 1px Rule, a 3px left edge: Caution Amber while it waits, Healthy Green once ready or decided) for a reviewer's report. The head row holds the review glyph in a 28px tile, "Review of `branch`", who reviewed it where, and the verdict badge. The badge is "Ready" in Healthy Green, or "Changes needed" in Fault Red when a finding is high and in Caution Amber otherwise. The body starts with the change as a two-column list: Problem, Now and How as 12.5px/600 Muted words in a 58px column, each with its sentence in Ink. Then the verdict box (8px radius, 8px by 12px, an 8% tint and a 1px ring at 28% of Fault Red, Caution Amber or Healthy Green): a 13.5px/600 line in the matching text color ("3 to fix: 2 high, 1 medium", "Nothing to fix", "No problems found"), the small notes in Ink 2 beside it, and the summary under it. Findings are grouped under High, Medium and Low heads (a 7px dot in Fault Red, Caution Amber or Strong Rule, the word and the count), and Low starts folded. Each is a 6px by 10px row with a checkbox, the title at 600, the problem, "Fix:" at 600 Ink 2 with the fix, and its `file:line` last in 11.5px Geist Mono, a Blue Ink link when the file is in the diff and Muted code when it is not. A finding without those parts shows its text alone. Screenshots follow the text as 120 by 76px thumbnails (6px radius, a 1px Rule ring, cropped from the top left, a zoom cursor); a screenshot that was not kept is a 12px Muted line saying why. Clicking a thumbnail opens a viewer dialog as wide as the image (at least 320px, 16px inside the window) with the name in mono, its size in Muted and a Close button over the image fitted to the window; clicking the image switches to its actual size, scrolling inside the dialog.

Below the findings, **Changes** is a 30px quiet toggle with a 14px chevron that turns 90 degrees when open and, once read, "n files" with the added count in Healthy Green text and the removed count in Fault Red text, each after its + or − sign. Open, a 12.5px Muted line names the base and the merge base commit in mono, says the folder is read as it is now, and says so in 600 Ink 2 when the branch has new commits since the review. The files are one bordered list (8px radius, 1px Rule between rows) of 34px buttons: chevron, an 18px mono status letter in a 1px Strong Rule square (M, A, D, R, ? for not committed, with the word for screen readers and in the tooltip), the path in 12px mono (a rename shows the old path in Muted and an arrow), and the counts or "binary". An open file's head takes the Side fill and its diff sits below in a 6px-radius frame that scrolls inside itself past 520px: 12px/1.6 mono rows with right-aligned Muted line numbers (only the new file's on a phone), added rows on an 11% green wash and removed rows on a 10% red wash with their + and − marks in the text colors, hunk headers on Side in Muted. The line a finding links to gets a 14% Blue Wash and a 2px Signal Blue left edge. **Show more** is a Blue Ink link button with the count left.

### Scan Cards
A Review Card for a scanner's report, with the scan glyph (four corner brackets and a midline) in the 28px tile. The head reads "Security scan of `folder`" (Dead code scan, Test gap scan), then who scanned it, the machine, the folder's path and branch in mono; the badge is "n issues found" in Caution Amber, or "Clean" in Healthy Green. Findings are the same rows; a `file:line` is a Blue Ink link whenever the path is relative and inside the folder. **Files** replaces **Changes**: the same 30px toggle with "n files", a Muted line naming the folder, and the same bordered list, each row a chevron, the file glyph in the 18px square, the path in mono and "n findings". An open file is the diff frame with a single Muted line number column and no washes; the line a finding links to gets the Blue Wash and edge. The foot holds Dismiss, a 32px select of the sessions in that folder plus "A new session", and the Brand button "Send n to session" or "Fix n in a new session"; on a phone each takes the full width at 38px.

**Scan** on a session card is a button with a 14px down chevron that opens a Menu of three two-line items (the kind at 500 Ink, a 12px Muted hint). **Scan** in the message box sits with Tasks and @ and opens the wide dialog "Scan a folder": Project (grouped by machine, folders under the machine's root first, worktrees left out) beside Branch (its own checkout's branch and each of its worktrees, marked "(worktree)"), then "Only this folder inside it" across both columns, the three kinds as Choice rows, a 12.5px Muted note, and Cancel with **Prepare scan** in the Side footer.

### Group Cards
A Dispatch step card for one step that starts several sessions, with the group glyph (one node fanning out to three) in the 28px tile. The head reads the group's title, then a Muted line "3 sessions · gathered when all are done, or after 1 hour", and the badge: "2 wait for you" in Caution Amber, "1 of 3 done" in Healthy Green, "Gathering", "Results below", or "Nothing started" in Muted. The children are one bordered list (8px radius, 1px Rule between rows, inset to line up with the title, flush at 14px on a narrow card): each row has the label at 13.5px/600, the machine, folder and branch in mono and the agent in a Muted line, its own badge (Waiting for you, Starting, Working, Needs you, Done, Ended, Rejected, Refused, Failed to start), the task clamped to three lines with **Show all**, and then one Muted line: "Running as `name` on hp", the refusal in Fault Red text, or "Your rule: ...". A waiting row has a 6% Caution Amber wash and its own quiet Reject, Edit and Approve; Edit swaps the task for the step editor in place. A started row has a quiet **Open**. Below the list a 12.5px Muted line says what happens to the results, and the foot holds the trail with **Reject all** and the Brand **Approve all** while more than one child waits.

A **Results** card uses the same frame and list with the checklist glyph: "Results of title", "All 3 sessions are done" or "Gathered after 1 hour, 1 of 2 sessions finished", and an "All done" (Healthy Green) or "Timed out" (Caution Amber) badge. Each row has the label, the session and branch in mono, a badge (Done, Partly done, Failed, Needs you, Still working, No result, Did not start), the summary at 13px and the details as a 13px Ink 2 list; a child without a result block shows the end of its screen in a closed disclosure, open when it needs an answer. Rows that started end with **Open** while the session runs and **Review branch**. A message Yardbell sent on the conversation's behalf is a user bubble on Side with a 1px dashed Strong Rule edge and a 12px Muted "Sent by Yardbell once the results were in" above the text.

### Now Cards
The Now page is one column at most 820px wide, under a 48px header with "Now" and its count. Cards come under 13px/600 group heads with the count in Muted ("An agent stands still 2"), 16px above every group after the first, 10px between cards. A card is Paper with the Card ring and 12px corners. Its head row holds a 30px icon tile with 8px corners (a Caution Amber wash for what asks, including an agent that asks to merge, a Fault Red wash for what went wrong, a Healthy Green wash for ready to merge), the title at 13.5px/600 (a pull request's title is its link, with a small external-link glyph), a 12px Muted line naming the session and machine with the risk chip, and the age right-aligned in Muted tabular figures. The body lines up with the title, 58px in (16px on a phone): what a terminal says sits in an 11.5px Geist Mono box on Side, other text at 13px. The foot, above a hairline, starts with a question's choices, the first in Brand, then **Not now** (quiet), **Open session** and the main action in Brand at the right end. Steps, proposals, runs and follow-ups keep their own cards from Dispatch and Pipelines. The end of the page says "2 hidden" in 12px Muted with a **Show** link, which opens a bordered list of rows (title, where and age, **Show again**). With nothing waiting, the empty state says "Nothing waits for you" under a check. A merge that needs to be sure asks once more in the app's choice dialog, its title the question ("This is high risk: payments. Merge it anyway?") and **Cancel** then **Merge it** in Fault Red. A click that comes within 400ms of the cards moving is let go, so a card that slid under the pointer is not the one decided. On the phone the cards are the app's Dispatch cards, grouped the same way, with pull to refresh.

### Insights
A dialog (880px wide, or 768px in the new interface, 16px inside the window on each side) that says what a session was asked for and how each request ended. The head has the session's name, its status as a badge (Running with the current state, Ended, or No longer running), and one 12.5px Muted line: machine, folder, branch, agent and when it started (or was watched since). The body scrolls on its own: first the pull request as a bordered row with its number, title and state, then one Ink line of totals ("Worked 1 h 40 min, waited for you 20 min. 2 test runs, 1 failed."), then the requests.

**Requests** are a bordered list with 1px Rule between rows, newest first, ten at a time. There is no row that only says Working, Idle or Waiting. A row is a disclosure on a time, text, chevron grid: the time at 12px Muted, what was asked at 13px/550 Ink clamped to two lines, the first line of the answer at 13px Ink 2 clamped to two lines, and "12 min, 6 commands, 2 files" at 12px Muted. In place of an answer stands "Working now" in Healthy Green text, "Waiting for you: ..." with its question in Caution Amber text, or "No answer." A row opens in place, lined up with its text, and shows the whole answer with its formatting, the question, **Files** in mono, **Tests and pull requests** (14px glyph, text, a **Passed** or **Failed** pill) and **Steps**. Side day rows ("Yesterday" or the date, 12px/600 Ink 2) stand only where the day changes, and none for today. A quiet **Show 2 earlier** or **Show 10 of 32 earlier** ends the list, or a Muted line when the oldest requests of a long session cannot be shown. A session without a request says "No request yet." in one Muted line. When two sessions share a folder and cannot be told apart, a Caution Amber line above the list says so.

**Details** is one closed disclosure for everything else: the title and the facts as 12px Muted labels over 13px Ink values, the task in a Side mono block with the saved task and version it came from, and the end of the terminal in a code block. An agent whose transcript Yardbell cannot read has no list. It shows the totals, **Test runs** and **End of its terminal**, with a Muted line that says why, and its tool calls go under Details as **What else Yardbell saw**. A session with nothing recorded has a Side panel titled "Nothing recorded yet" saying the next check of the machine starts it. The Side footer has a 12.5px Muted hint, a quiet **Close** and the Brand **Suggest a better prompt**. On a phone the dialog fills the screen with 16px gutters, an opened request uses the full width, and the footer drops its hint for two 40px buttons. A Workspace pane's head has a 24px **⋯** button for its Menu: Insights, Suggest a better prompt, then a **Swap with** entry per other pane, each with that pane's number and title.

### Diagrams
A page in the main menu, after Pipelines. The head has the title and the Brand **Draw architecture**, disabled until a machine is ready. Machines that are not ready come first as hairline rows with a status word and **Install** or **Check again**, then the diagrams as rows of a Blue Ink name with a 12.5px Muted folder, machine and time, a **Build from this**, a **Draw again** and a quiet danger **Delete**. An empty list has a Side panel. Opening a diagram replaces the list with a head of **Back**, its name and place, over a sandboxed frame filling the window, with a 1px Rule and 8px radius. **Draw architecture** is a wide dialog with a two-part Segmented choice of A folder's code or A description, a line on tokens and sharing, Machine, then either Folder and an optional focus or a description box and where to save it, with a name box for a new folder, and Agent. **Draw** waits until the choice is complete.

### Dispatch Attachments
Files wait in a row above the composer's text, 10px in from its edges: 32px chips on Side with a 1px Rule and 8px radius, at most 240px wide, holding a 24px thumbnail (4px radius) or a 16px document glyph in Muted, the name at 12.5px/500 Ink 2 with an ellipsis, the size in 12px Muted and a 24px quiet remove cross. While files are dragged over the conversation the composer's border turns dashed Signal Blue with its focus ring. The paperclip is an icon-only composer tool before Tasks. A sent message shows its files under the text in the user bubble: an image as a 120 by 76px thumbnail (6px radius, cropped from the top left) over its name, other files as a 16px glyph and the name, each a Paper tile with a 1px Rule. A tile opens its file over the conversation in the screenshot viewer, with the name, the size and Close in its head: an image fitted to the window, a PDF in the engine's own PDF viewer at up to 900px wide, a text file in 12px mono. It never opens a new tab, because the desktop app loads one in place of the whole page. A refused file never becomes a chip: the toast names it and says why.

### Task History
A wide dialog: "History of `name`" with a quiet Close, a 12.5px Muted line on what restoring does, then **Compare** and **with**, two 32px version selects, over a Side frame (8px radius, 1px Rule, 12.5px/1.6 mono, scrolling past 240px) where added words have a 16% Healthy Green wash in Healthy Green text and removed words a 13% Fault Red wash in Fault Red text, struck through. The versions are one bordered list, newest first: "Version 3" at 600, the date (or "Comes with Yardbell") and a note like "Restored from version 1" in 12px Muted, a **Current** pill on the current one and a quiet **Restore** on the others, and the text below in 12px mono, scrolling past 120px. The Side footer counts the versions kept and holds **Reset to the default** for a changed default and the Brand **Done**. The task editor in Dispatch's sidebar shows "Version 3" in 12px Muted with a **History** Blue Ink link. A message sent from a task, or asking for a better prompt, is a user bubble with a 12px Muted line above it naming the task and version, or the session; a reply with a proposed prompt ends with **Save as a new task** and the Brand **Save as version n of** the task.

### About
The last Settings section. A panel whose head row holds "Yardbell 0.6.9" (15px/600, tabular) and the update state in 13px: "Up to date" in Healthy Green text after an 8px green dot, "0.7.1 is available" as a 500-weight Blue Ink link to that release, "Checking for updates…" in Muted, or "Couldn't check for updates" in Muted with the reason in its tooltip and a quiet **Try again** button at the row's end. Below a 1px Rule, a facts list: a 112px Muted label column and an Ink value column at 13px, 8px by 16px gaps, with build ids and paths in Geist Mono and long values wrapping anywhere; on a phone each label sits above its value. A last row of Blue Ink links with the 13px external icon (release notes, changelog, docs) sits above another 1px Rule. When the desktop app's version differs from the server's, a warn banner above the panel names both versions and which one to update. The sidebar's "Running on" line ends with the server version ("v0.6.9", Muted, underlined on hover) linking to this section.

### Menu Bar Panel
The macOS app's left click on the menu bar icon: a 340px borderless window under the icon, kept 8px inside the screen, on Paper with a 1px Strong Rule edge and 12px padding, light or dark with the system. The main view stacks three blocks 12px apart. **Machines** (12px/600 Muted title) is a Side card with a 1px Rule and 8px radius holding one button row per machine: the state dot, the name at 600, "up" or the red down reason on the right, then a Memory line and a CPU line on a 52px label, bar, 96px value grid. Memory uses the Memory Bar drawing; CPU is a single Memory Gray fill of the 1-minute load per core, capped at 100%, with the raw load in its tooltip; both turn Caution Amber at 85% and Fault Red at 95%. **Sessions** lists the openable sessions as 32px rows named like their tabs, with the Working chip on busy ones; the list scrolls past 288px. The bottom row, under a 1px Rule, holds New session, Open Yardbell (primary) and a 32px gear button. The gear swaps in the settings view: a back arrow beside a 14px/600 "Settings" heading, Side cards of 32px switch rows (28 by 16px, Brand when on) under **Notifications on this Mac** and **Startup**, and a bottom row with Disconnect and Quit Yardbell in Fault Red text. Esc goes back, then closes; the panel closes when it loses focus and reopens on the main view. Linux keeps the native menu, since its tray reports no clicks.

## Do's and Don'ts

### Do:
- **Do** put every signed-in page on the App rail with the Paper canvas, and keep Dashboard as the first link in the page menu.
- **Do** use cards with the hairline Card ring for machines, peers, lists and panels.
- **Do** keep exactly one Brand button per view region, placed last in its row.
- **Do** pair every status dot or tinted bar with a word naming the state, set in the matching text color.
- **Do** set branches, ports and commands in Geist Mono and keep all numbers tabular.
- **Do** draw resource figures to scale (the memory bar) instead of reporting them as percentages alone.
- **Do** design every state a machine or session can be in: connected, timed out, last known, outside tmux, tunnel down, empty.
- **Do** define both light and dark values for any new color token, in all three theme blocks of `style.css`.
- **Do** use inline stroked SVG icons at 16px with stroke 1.6.

### Don't:
- **Don't** use heavy or colored shadows on in-flow surfaces; the ring and the bevel are the only depth there.
- **Don't** fill a button with blue, introduce a second accent hue, or use green, amber or red for anything but state.
- **Don't** add gradients, glows, mascots or motion for its own sake. The only loops are the Working pulse (stopped under reduced motion) and the setup step spinner, and both report live work.
- **Don't** add a display typeface or a heading larger than 18px; the page title is the top of the scale.
- **Don't** call `focus()` from a page that can be hidden behind another tab or panel without checking `document.hasFocus()` first; in the desktop app it takes the keyboard from the terminal.
