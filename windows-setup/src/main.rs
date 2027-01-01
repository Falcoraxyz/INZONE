//! The INZONE installer for Windows: one small windowed exe that carries the
//! browser, puts it under `%LOCALAPPDATA%\Programs\INZONE`, adds shortcuts and
//! an entry in Settings › Apps, and writes the uninstaller it leaves behind.
//!
//! Run with `/S` for a silent install (no prompts, no desktop shortcut, no
//! launch).

use std::ffi::{OsStr, c_void};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const APP_NAME: &str = "INZONE";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const APP_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/inzone.exe.z"));
const APP_SIZE_TEXT: &str = env!("INZONE_APP_BYTES");

fn app_size() -> usize {
    APP_SIZE_TEXT.parse().unwrap_or(0)
}
const LICENSE: &str = include_str!("../../LICENSE");
const UNINSTALL_VBS: &str = include_str!("uninstall.vbs");

/// CREATE_NO_WINDOW: helper processes must never flash a console.
const NO_WINDOW: u32 = 0x0800_0000;

const MB_OK: u32 = 0x0;
const MB_YESNO: u32 = 0x4;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONQUESTION: u32 = 0x20;
const MB_ICONWARNING: u32 = 0x30;
const IDYES: i32 = 6;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn msg(text: &str, utype: u32) -> i32 {
    let text = text.replace('\n', "\r\n");
    let t = wide(&text);
    let c = wide(APP_NAME);
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), utype) }
}

fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(key).unwrap_or_default())
}

fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join("Programs").join(APP_NAME)
}

fn start_menu_shortcut() -> PathBuf {
    env_dir("APPDATA")
        .join(r"Microsoft\Windows\Start Menu\Programs")
        .join(format!("{APP_NAME}.lnk"))
}

fn desktop_shortcut() -> PathBuf {
    env_dir("USERPROFILE")
        .join("Desktop")
        .join(format!("{APP_NAME}.lnk"))
}

fn run_hidden(program: &str, args: &[&OsStr]) -> std::io::Result<std::process::ExitStatus> {
    Command::new(program)
        .args(args)
        .creation_flags(NO_WINDOW)
        .status()
}

/// A path as a PowerShell single-quoted string.
fn ps_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// Make a shortcut through WScript.Shell (shipped with Windows). The paths go
/// into the script itself because `powershell -Command` glues any following
/// arguments onto the command text instead of binding them to `$args`.
fn shortcut(lnk: &Path, exe: &Path) {
    let icon = format!("{},0", exe.display());
    let dir = exe.parent().unwrap_or(Path::new("."));
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $s = $ws.CreateShortcut({lnk}); \
         $s.TargetPath = {exe}; \
         $s.WorkingDirectory = {dir}; \
         $s.IconLocation = {icon}; \
         $s.Description = 'INZONE'; \
         $s.Save()",
        lnk = ps_quote(&lnk.display().to_string()),
        exe = ps_quote(&exe.display().to_string()),
        dir = ps_quote(&dir.display().to_string()),
        icon = ps_quote(&icon),
    );
    if let Some(parent) = lnk.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = run_hidden(
        "powershell.exe",
        &[
            OsStr::new("-NoProfile"),
            OsStr::new("-NonInteractive"),
            OsStr::new("-ExecutionPolicy"),
            OsStr::new("Bypass"),
            OsStr::new("-Command"),
            OsStr::new(&script),
        ],
    );
}

fn reg_add(key: &str, name: &str, kind: &str, value: &str) {
    let _ = run_hidden(
        "reg.exe",
        &[
            OsStr::new("add"),
            OsStr::new(key),
            OsStr::new("/v"),
            OsStr::new(name),
            OsStr::new("/t"),
            OsStr::new(kind),
            OsStr::new("/d"),
            OsStr::new(value),
            OsStr::new("/f"),
        ],
    );
}

/// The browser, unpacked from what this exe carries.
fn unpack_app() -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(app_size());
    flate2::read::ZlibDecoder::new(APP_BYTES)
        .read_to_end(&mut out)
        .map_err(|e| format!("Couldn't unpack the app:\n{e}"))?;
    Ok(out)
}

fn write_registry(dir: &Path, exe: &Path, uninstaller: &Path) {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\INZONE";
    let dir_text = dir.display().to_string();
    reg_add(key, "DisplayName", "REG_SZ", APP_NAME);
    reg_add(key, "DisplayVersion", "REG_SZ", VERSION);
    reg_add(key, "Publisher", "REG_SZ", APP_NAME);
    reg_add(key, "InstallLocation", "REG_SZ", &dir_text);
    reg_add(key, "DisplayIcon", "REG_SZ", &format!("{},0", exe.display()));
    reg_add(
        key,
        "UninstallString",
        "REG_SZ",
        &format!("wscript.exe \"{}\"", uninstaller.display()),
    );
    reg_add(key, "NoModify", "REG_DWORD", "1");
    reg_add(key, "NoRepair", "REG_DWORD", "1");
    reg_add(
        key,
        "EstimatedSize",
        "REG_DWORD",
        &format!("{}", app_size() / 1024),
    );
}

/// Is the Edge WebView2 runtime on this PC? Checked, never required: the app
/// says so itself if pages can't open.
fn webview2_present() -> bool {
    const CLIENT: &str = r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    match Command::new("reg.exe")
        .args(["query", CLIENT, "/v", "pv"])
        .creation_flags(NO_WINDOW)
        .output()
    {
        Ok(out) => out.status.success(),
        Err(_) => true,
    }
}

fn install(silent: bool) -> Result<(), String> {
    let dir = install_dir();
    let exe = dir.join("inzone.exe");
    let uninstaller = dir.join("uninstall.vbs");
    let already = exe.exists();

    if !silent {
        let text = if already {
            format!(
                "INZONE {VERSION} is already installed.\n\nReinstall it in place?\n\n{}",
                dir.display()
            )
        } else {
            format!(
                "Install INZONE {VERSION} for this user?\n\nIt goes in:\n{}\n\nYou can remove it later from Settings › Apps, or with the uninstaller in that folder.",
                dir.display()
            )
        };
        if msg(&text, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return Ok(());
        }
        if !webview2_present() {
            msg(
                "The Microsoft Edge WebView2 runtime was not found.\n\nINZONE uses it to show pages. If pages don't open, install it from Microsoft's site.",
                MB_OK | MB_ICONWARNING,
            );
        }
    }

    // A running copy keeps its exe locked, so it is closed first.
    let _ = run_hidden(
        "taskkill.exe",
        &[OsStr::new("/IM"), OsStr::new("inzone.exe"), OsStr::new("/F")],
    );

    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Couldn't create {}:\n{e}", dir.display()))?;
    let app = unpack_app()?;
    std::fs::write(&exe, &app).map_err(|e| format!("Couldn't write the app:\n{e}"))?;
    std::fs::write(dir.join("LICENSE.txt"), LICENSE)
        .map_err(|e| format!("Couldn't write the license:\n{e}"))?;
    std::fs::write(&uninstaller, UNINSTALL_VBS.replace('\n', "\r\n"))
        .map_err(|e| format!("Couldn't write the uninstaller:\n{e}"))?;

    shortcut(&start_menu_shortcut(), &exe);
    let desktop = if silent {
        false
    } else {
        msg(
            "Put a shortcut on the Desktop too?",
            MB_YESNO | MB_ICONQUESTION,
        ) == IDYES
    };
    if desktop {
        shortcut(&desktop_shortcut(), &exe);
    }

    write_registry(&dir, &exe, &uninstaller);

    if !silent {
        let answer = msg(
            "INZONE is installed.\n\nLaunch it now?",
            MB_YESNO | MB_ICONQUESTION,
        );
        if answer == IDYES {
            let _ = Command::new(&exe).spawn();
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let silent = std::env::args()
        .skip(1)
        .any(|a| a == "/S" || a == "--silent" || a.eq_ignore_ascii_case("/silent"));
    match install(silent) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            if !silent {
                msg(&err, MB_OK | MB_ICONERROR);
            }
            std::process::ExitCode::FAILURE
        }
    }
}
