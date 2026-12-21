# Why INZONE

INZONE is a quiet browser: one field, a column of tabs, and the page. Nothing
in the way, nothing phoning home. Two kinds of people get something extra out
of that: AI agents that need to drive a real browser, and anyone who lives in
one all day.

## For AI agents

INZONE speaks MCP. An agent's client launches `inzone.exe --mcp`, and the
bridge forwards tool calls to the running browser over a local socket.

**What an agent can do**

| Tool | What it does |
|---|---|
| `list_tabs` | every open tab: id, title, address, workspace, which is in front |
| `current_url` | the address and title of the page in front |
| `page_title` | the page's title |
| `page_text` | the page's text (up to 20000 characters) |
| `list_links` | the links on the page, as text and address |
| `open_url` | open an address in a new tab |
| `switch_tab` / `close_tab` | bring a tab forward, close one |
| `click_element` | click the first element matching a CSS selector |
| `type_text` | focus a field and type into it, firing the usual input events |
| `scroll_page` | scroll about a screen, down or up |

**Why it is safe to hand over**

- **You are asked.** Reading the tab list and titles runs directly; page
  text, links, clicks, typing, scrolling, and anything that opens, switches
  or closes a tab first shows an Allow / Deny strip in the window. `Esc`
  denies. Nothing acts behind your back.
- **Local only.** The socket listens on 127.0.0.1 with a per-run port and
  token (`control.json` beside the other data files), and there is no cloud
  service of ours to talk to.
- **You can shut it off.** Settings › Privacy › "Let coding agents use
  INZONE" denies everything, even reads.

**Why it fits agent work**: the browser is where the real state lives -
signed-in pages, dashboards, docs. An agent that can look at what you are
looking at, and click and type with your approval, is far more useful than
one that only fetches URLs.

## For every day

**One field.** Type an address or a few words. `Ctrl+K` switches to any open
tab by typing part of its name; a leading `>` turns the field into a command
palette with everything the browser can do.

**Tabs that stay out of the way.** Workspaces group tabs, tab groups fold
related tabs together inside one, panes split one tab into up to four pages
side by side (nesting any way you like), pinned tabs shrink to tiles, and the
whole thing comes back after a restart - with restored tabs waiting to load
until you click them.

**A keyboard-first shell.** `Ctrl+B` is a tmux-style prefix: split, move,
close. Every shortcut can be changed in Settings.

**Quiet privacy work.** Ads and trackers are refused at the network level
before they leave the PC, filter lists load from a folder, tracking
parameters are stripped from addresses you open, and hiding an element on a
site keeps it hidden before the next page paints.

**The usual browser furniture, done plainly.** Bookmarks with folders and
tags (import/export from Chrome, Edge, Firefox), history offered by how often
and how recently you visit, downloads, find in page, reading mode, password
saving through WebView2, extensions, themes, and an updater that only checks
where you point it.

## At a glance

- Real page engine: WebView2, the Edge engine already on Windows
- Small footprint: one Rust binary, no bundled browser engine
- Nothing sent anywhere but an update check: no telemetry, no analytics, no crash reports
- Everything local: history, bookmarks, passwords and cookies stay on the PC
- Open source, MIT licensed
