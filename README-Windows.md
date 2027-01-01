# INZONE for Windows

INZONE is a Rust port of Search, the quiet browser, that runs on Windows 10 and 11.
It keeps the Mac app's idea: a column of tabs on the left, the page on the
right, one field for addresses and searches, and nothing else in the way.

It uses **WebView2** (the Edge engine already installed on every current
Windows PC), so there is no second copy of a browser engine to download or
keep in memory, and the shell around it is native Rust.

## Build and run

Requirements: a Rust toolchain (`rustup` on Windows, MSVC host) and the
WebView2 runtime (installed with Windows 10/11 by default; otherwise grab the
Evergreen Runtime from Microsoft).

```powershell
cargo run            # debug build with a console for logs
cargo build --release
.\target\release\inzone.exe
```

The window and taskbar icon is the INZONE mark from `Icon/inzone.png`
(taken from the ZONE icon pack in `Icon/ZONE-icon-pack/`), compiled into the
binary, so a copied exe keeps its face. The pack also has the `.ico` and
`.icns` for shortcuts and other platforms.

## Install

`windows-setup\build.ps1` builds the browser and then the installer that
carries it, leaving `INZONE-Setup-0.2.0.exe` in the repository root.

The installer needs no admin rights: it puts INZONE in
`%LOCALAPPDATA%\Programs\INZONE`, adds a Start menu shortcut (and a Desktop
one if you want), registers it under Settings › Apps, and leaves an
uninstaller in that folder. `INZONE-Setup-0.2.0.exe /S` installs silently.
Uninstall from Settings › Apps, or by running `uninstall.vbs` there; it also
offers to delete your browsing data.

`cargo test` runs the unit tests for address handling, the store and the
page scripts.

## What it does

- **One field.** `Ctrl+L` focuses it anywhere; type an address or a few words.
  `Ctrl+K` switches to any open tab by typing part of its name or address.
- **Tabs down the left.** Pin tabs into a compact tile row, drag rows to
  reorder, `Ctrl+Tab` cycles, `Ctrl+1`–`Ctrl+9` jump. Tabs from last session
  come back; restored tabs wait to load until you click them.
- **Split a tab into panes**, herdr-style: up to four pages side by side, each
  with its own webview and keyboard focus (the sidebar shows the count). Drag
  the divider between panes to resize them; the sizes come back next time.
- **Workspaces**, the column's top level: named groups of tabs, each with its
  own tab list. Click one to switch, `+` to add, the small `×` to close one
  (its tabs move next door). The session remembers them all.
- **Tab groups** inside a workspace: right-click a tab to start one, drag
  tabs onto its header to add them, click the header to fold it. A group has
  a name (double-click to rename), a colour and its own menu, and it comes
  back with the session.
- **More than one window**: "Open in new window" in a tab's menu shows that
  tab in a second window. Each window has its own tab in front, field,
  panels and page placement; a page is shown in one window at a time, and
  closing a window hands its pages back. The tabs come back after a restart;
  the extra windows do not.
- **English or Indonesian**: the interface's language is chosen in
  Settings › Appearance › Language. English is the source; Indonesian is
  translated phrase by phrase, and anything not translated yet stays in
  English.
- **A prefix key**, like tmux: `Ctrl+B` then a key.
- **A music screen**: with a video or music playing, `Ctrl+B` then `m` turns
  its pane into an INZONE player - the sound's spectrum as a line, with
  play/pause, speed and volume working on the page's own player. `m` again
  puts the page back.
- **A command palette**: type `>` in the field for every command, or `Ctrl+K`
  to switch tabs.
- **Private tabs** (`Ctrl+Shift+N`) use an isolated WebView2 profile and are
  never written to history or the session.
- **Find in page** (`Ctrl+F`), **reading mode** (`Ctrl+Shift+R`, with its
  column width and text size chosen in Settings),
  **hide anything for good** (`Ctrl+Shift+H`, review with `Ctrl+Shift+U`),
  and stripped tracking parameters (`utm_*`, `fbclid`, `gclid`, …) from
  addresses you open.
- **Ads and trackers blocked at the network level**: requests to ad and
  tracker hosts (doubleclick, googlesyndication, amazon-adsystem, taboola,
  …) are answered by the browser before they leave the PC, and the usual ad
  slots are hidden before the page paints. The shield in the status line
  shows how many requests a page had blocked. The switch in Settings turns
  it off, and one site can be excused.
- **Filter lists, matched by Brave's engine** (`adblock-rust`, the engine
  Brave uses): Adblock/EasyList syntax, including `$domain`, resource types
  and `##` cosmetic rules, loaded from every `.txt` in
  `%APPDATA%\INZONE\Filters\`. `>update filter lists` in the palette downloads
  Brave's and uBlock Origin's lists from Brave's mirror into that folder;
  `>reload filter lists` picks up lists you add yourself. The scriptlets those
  lists call (`+js(...)`, such as `json-prune`) are INZONE's own small
  implementations, and the update command also fetches Brave's own scriptlet
  bundle so Brave's rules behave as they do in Brave.
- **Extensions**: unpacked Chrome-style extensions load from the data
  folder's `Extensions` directory. The puzzle icon at the bottom of the
  column (also Menu › Extensions, `>extensions`, or Settings › Extensions)
  lists them; **Open** launches an extension's popup or options page in a
  new tab, and the switch turns one on or off. This is WebView2's own
  extension support (manifest v2 and v3). Extensions
  from the Chrome Web Store install from the store page's **Add to Chrome**
  button (INZONE takes over the CRX download, checks its signature and unpacks
  it) or from `>install extension` with a store link on the clipboard;
  `>update extensions` checks installed store extensions for newer versions.
  Managed extensions can also be reloaded by hand from the data folder.
- **Passwords and form filling** through WebView2's own manager: it offers to
  save a sign-in once it works and fills it next time. Everything stays in the
  local WebView2 profile, encrypted by Windows; the switch is in Settings and
  "Clear cookies & data" wipes it.
- **Bookmarks, history and downloads** each get a searchable panel.
  Bookmarks have folders (new, rename, delete, browse with a breadcrumb),
  inline title edits, and import/export in the HTML format Chrome, Edge and
  Firefox use (`Ctrl+Shift+O` opens the panel).
- **Float the video** (`Ctrl+Shift+P`): the page's video goes to its own
  small window that stays above other apps, picture-in-picture style.
- **Light, dark or the system's**, and the frame and pages follow.

## Keyboard

| | |
|---|---|
| `Ctrl+T` new tab · `Ctrl+Shift+N` new private tab · `Ctrl+W` close | `Ctrl+Shift+T` reopen closed · `Ctrl+Tab` next · `Ctrl+1`–`9` jump |
| `Ctrl+L` address · `Ctrl+K` switch tab · `Ctrl+R` reload · `Ctrl+F` find | `Ctrl+Shift+R` reading mode · `Ctrl+Shift+H` hide · `Ctrl+Shift+U` review hidden |
| `Ctrl+Shift+B` bookmark · `Ctrl+H` history · `Ctrl+J` downloads · `Ctrl+,` settings | `Tab` or `Ctrl+S` fold the column · `Alt+←` `Alt+→` back, forward · `F12` dev tools |
| `Ctrl+Shift+O` bookmarks · `Ctrl+Shift+P` float the video · `Ctrl+Shift+C` copy address | `Ctrl+Shift+V` paste and go · `Ctrl++` `Ctrl+-` `Ctrl+0` zoom |

With `Ctrl+B` held as a prefix: `|` (or `s`) splits the focused pane side by
side, `-` splits it stacked (splits nest in any direction, up to four panes),
`h`/`j`/`k`/`l` (or the arrows) move between panes by where they are, `x`
closes the focused pane, `c` opens a tab, `n`/`p` switch tabs, `w` closes the
tab, `Esc` cancels. The status line shows the prefix, the focused pane
(`2/3`) and hints for the keys.

The web page forwards these shortcuts back to the browser, so they work
whether the page or the frame has the keyboard.

## Agent control

While INZONE runs it listens on a local socket (127.0.0.1; the per-run port
and token live in `%APPDATA%\INZONE\control.json`). An MCP client can launch
`inzone.exe --mcp` as its server: that bridge speaks MCP over stdio and
forwards to the socket. The tools are `list_tabs`, `current_url`,
`page_title`, `page_text`, `list_links`, `open_url`, `switch_tab`,
`close_tab`, `click_element`, `type_text` and `scroll_page`. Reading a title
or the tab list runs directly; page text, links, clicks, typing, scrolling,
and anything that opens, switches or closes a tab first shows an Allow / Deny
strip in the window (`Esc` denies).

## Updates

INZONE checks for a newer release at launch and once an hour, reading the
manifest address from the settings (`update_url`, this project's
`https://falcoraxyz.github.io/INZONE/update.json` by default).
`INZONE_UPDATE_URL` overrides it, and an empty address turns checks off. The
Check for updates button in Settings › About asks the same address by hand.
The URL points at a small JSON manifest:

```json
{ "version": "0.2.0", "url": "https://host/INZONE-Setup-0.2.0.exe",
  "sha256": "…", "notes": "what changed" }
```

A newer version shows as a notice; `>install update` in the palette
downloads it, checks its SHA-256, and hands it to the installer.

## Signing

`build.ps1` signs `inzone.exe` and the installer when a code-signing
certificate is configured, and skips it otherwise:

```powershell
$env:INZONE_SIGN_CERT = "C:\path\to\cert.pfx"   # or a thumbprint in your store
$env:INZONE_SIGN_PASS = "its password"
.\windows-setup\build.ps1
```

`windows-setup\sign.ps1` does the work with the Windows SDK's `signtool`
(SHA-256, timestamped). The app is signed before the installer is built,
since the installer embeds it. A self-signed certificate proves the
pipeline but does not satisfy SmartScreen; that takes a certificate from a
trusted authority.

## Performance, as measured

On a 1080p Windows desktop, numbers vary by machine and by what else runs:

- first window: about 1.4 s from launch
- one blank tab: about 207 MB working set in the main process
- example.com loaded: about 214 MB in the main process, and about 525 MB
  summed over the 7 processes INZONE owns (WebView2's helpers included -
  the sum overstates real use, since working set counts shared pages once
  per process)
- release binary about 16 MB, installer about 17 MB

## Where things live

- `%APPDATA%\INZONE\` – `prefs.json`, `bookmarks.json`, `history.json`,
  `downloads.json`, `hidden.json`, `session.json`
- `%LOCALAPPDATA%\INZONE\WebView2\` – cookies, site data and cache
  (WebView2's profile)
- `%USERPROFILE%\Downloads\` – downloaded files

Set `INZONE_DATA_DIR`, `INZONE_WEBVIEW_DIR` or `INZONE_DOWNLOADS_DIR` to
override these (useful for tests and portable setups).

## How it is put together

```
src/
  main.rs      window options, entry point
  app.rs       state: tabs, webviews, shortcuts, events, persistence
  logic.rs     address resolution, site keys, titles (pure, tested)
  i18n.rs      interface words: English source, Indonesian translation
  scripts.rs   the JavaScript added to every page (hidden rules, ads,
               find, reading mode, hide picker, shortcut forwarding)
  store.rs     JSON files in the data folder (tested)
  theme.rs     light/dark palette, type, Segoe UI loading
  widgets.rs   hand-drawn vector icons and small UI helpers
  ui/          the column, the content area, and the panels
```

`eframe`/`egui` draw the frame (column, field, panels) and `wry` hosts one
WebView2 per tab. Because a native webview always floats above egui's
surface, the layout decides each frame whether the page is visible: panels
and the field drawer take its place, and it is hidden while they are open.

## License

MIT, as the original. "Search" and its icon are Office Commun's; rename a
fork before distributing it under another name.
