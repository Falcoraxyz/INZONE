# INZONE

A quiet browser for Windows, written in Rust on **WebView2** - the engine
already on every Windows 10/11 PC. One field, a column of tabs, and the page;
nothing else in the way, and nothing phoning home.

It is a Windows port of **Search**, the Mac browser by Office Commun
([searchbrowser.app](https://searchbrowser.app)). The original Mac README is
kept in [README-SEARCH.md](README-SEARCH.md).

![INZONE's home page, with the command palette open](.github/inzone-home.png)

![INZONE showing a page, with the tab column down the left](.github/inzone-page.png)

- **Why use it** - for AI agents and for everyday work: [BENEFITS.md](BENEFITS.md)
- **Build, run, install, everything else**: [README-Windows.md](README-Windows.md)

## Quick start

```powershell
cargo run                 # debug build
cargo build --release
.\target\release\inzone.exe
```

Or run `INZONE-Setup-0.1.0.exe` (made by `windows-setup\build.ps1`) to install
it for the current user, with Start menu and Settings › Apps entries.

## What it does

- **One field.** Type an address or a few words; `Ctrl+K` switches to any open
  tab; a leading `>` is a command palette with everything the browser does.
- **Tabs, workspaces and panes.** Tabs down the left, grouped into named
  workspaces and, inside them, tab groups that fold away; a tab can split into
  up to four panes in any nesting, each with its own page. `Ctrl+B` is a
  tmux-style prefix key. Sessions come back after a restart, and a tab can
  open in a second window, each window with its own tab in front.
- **Quiet privacy.** Ad and tracker requests are refused at the network level
  before they leave the PC; Adblock-style filter lists load from a folder;
  tracking parameters are stripped from addresses; hiding an element on a site
  keeps it hidden before the page paints.
- **The usual furniture.** Bookmarks with folders and tags (HTML
  import/export), history ranked by how often you go back, downloads, find in
  page, reading mode, video picture-in-picture, password saving, extensions
  (unpacked or from the Chrome Web Store, signature-checked), themes, and an
  updater that only checks where you point it.
- **Agent control.** `inzone.exe --mcp` is an MCP bridge: an agent can read
  pages and click, type and scroll, with an Allow / Deny strip in the window
  for anything that acts. See [BENEFITS.md](BENEFITS.md).

## Keyboard, at a glance

`Ctrl+T` new tab · `Ctrl+W` close · `Ctrl+L` address · `Ctrl+F` find ·
`Ctrl+Shift+R` reading mode · `Ctrl+Shift+H` hide something · `Ctrl+H`
history · `Ctrl+J` downloads · `Ctrl+,` settings · `Tab` fold the column
away · `Alt+←` `Alt+→` back and forward.

With `Ctrl+B` as a prefix: `|` split right, `-` split down, `h/j/k/l` move
between panes, `x` close pane, `c` new tab, `w` close tab. Every shortcut can
be changed in Settings.

## Where things live

- `%APPDATA%\INZONE\` - settings, bookmarks, history, session, hidden rules
- `%LOCALAPPDATA%\INZONE\` - the WebView2 profile (cookies, passwords, cache)
  and the browser's own files
- `%USERPROFILE%\Downloads\` - downloaded files

## License

MIT - see [LICENSE](LICENSE). "Search" and its icon are Office Commun's;
INZONE is the Windows port and keeps the same license.
