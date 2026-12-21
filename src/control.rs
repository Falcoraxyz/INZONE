//! Agent control: a small JSON protocol over a local socket through which a
//! coding agent can ask the browser to do things, and the MCP tool surface
//! the `inzone-mcp` bridge exposes to it.
//!
//! The protocol is one JSON object per line. What an agent may do without
//! asking is a policy decision made here, in the open: reading what is on
//! screen is free, touching tabs needs the person's say-so.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::logic;

/// One thing an agent can ask the browser to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "snake_case")]
pub enum Request {
    /// The open tabs, with their ids, titles and addresses.
    ListTabs,
    /// What the focused pane is showing.
    CurrentUrl,
    /// Open an address in a new tab.
    OpenUrl { url: String },
    /// Bring a tab to the front.
    SwitchTab { id: u64 },
    /// Close a tab.
    CloseTab { id: u64 },
    /// What the focused page shows, as plain text.
    PageText,
    /// The focused page's title.
    PageTitle,
    /// The links on the focused page.
    ListLinks,
    /// Click the first element matching a CSS selector.
    ClickElement { selector: String },
    /// Focus the element matching a selector and type into it.
    TypeText { selector: String, text: String },
    /// Scroll the page by about a screen, down or up.
    ScrollPage { down: bool },
    /// The tools the focused page registered through WebMCP
    /// (`navigator.modelContext`).
    PageTools,
    /// Run one of the focused page's WebMCP tools.
    PageToolCall { name: String, arguments: Value },
}

impl Request {
    /// Refuse what could never be a sensible command (a script URL, a huge
    /// address), and tidy what can.
    pub fn validated(self) -> Result<Request, String> {
        match self {
            Request::OpenUrl { url } => {
                let url = url.trim().to_string();
                if url.is_empty() || url.len() > 4096 {
                    return Err("empty or oversized address".into());
                }
                if !logic::is_loadable(&url) {
                    return Err("only http, https and file addresses can be opened".into());
                }
                Ok(Request::OpenUrl { url })
            }
            Request::ClickElement { selector } => {
                let selector = selector.trim().to_string();
                if selector.is_empty() || selector.len() > 500 {
                    return Err("missing or oversized selector".into());
                }
                Ok(Request::ClickElement { selector })
            }
            Request::TypeText { selector, text } => {
                let selector = selector.trim().to_string();
                if selector.is_empty() || selector.len() > 500 {
                    return Err("missing or oversized selector".into());
                }
                if text.len() > 2000 {
                    return Err("text too long (2000 characters at most)".into());
                }
                Ok(Request::TypeText { selector, text })
            }
            Request::PageToolCall { name, arguments } => {
                let name = name.trim().to_string();
                if name.is_empty()
                    || name.len() > 64
                    || !name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                {
                    return Err("a tool name is 1 to 64 letters, digits, _ or -".into());
                }
                if arguments.to_string().len() > 10_000 {
                    return Err("arguments too long".into());
                }
                Ok(Request::PageToolCall { name, arguments })
            }
            other => Ok(other),
        }
    }
}

/// Whether a request can run on its own or needs the person's say-so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    None,
    Ask,
}

pub fn consent_for(req: &Request) -> Consent {
    match req {
        Request::ListTabs | Request::CurrentUrl | Request::PageTitle => Consent::None,
        // The page's words and links can hold anything the person was
        // reading, so they are asked about like the tabs are.
        Request::PageText
        | Request::ListLinks
        | Request::OpenUrl { .. }
        | Request::SwitchTab { .. }
        | Request::CloseTab { .. }
        | Request::ClickElement { .. }
        | Request::TypeText { .. }
        | Request::ScrollPage { .. } => Consent::Ask,
        // The tool list is metadata; running a tool acts on the page.
        Request::PageTools => Consent::None,
        Request::PageToolCall { .. } => Consent::Ask,
    }
}

/// What happens to a request: run it, ask the person, or refuse outright
/// (when agent control is turned off in Settings).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Run,
    Ask,
    Deny,
}

pub fn gate(agent_control: bool, req: &Request) -> Gate {
    if !agent_control {
        return Gate::Deny;
    }
    match consent_for(req) {
        Consent::None => Gate::Run,
        Consent::Ask => Gate::Ask,
    }
}

/// A page read: what to pull out of the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRead {
    Text,
    Title,
    Links,
}

/// The JavaScript for a read. It runs in the page and its value comes back as
/// JSON through WebView2's script callback.
pub fn page_script(kind: PageRead) -> &'static str {
    match kind {
        PageRead::Text => {
            "(() => { const t = document.body ? document.body.innerText : ''; return t.slice(0, 20000); })()"
        }
        PageRead::Title => "document.title",
        PageRead::Links => {
            "Array.from(document.querySelectorAll('a[href]')).slice(0, 200).map(a => ({ text: (a.innerText || '').trim().slice(0, 200), href: a.href }))"
        }
    }
}

/// Something done to the page rather than read from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interact {
    Click,
    Type,
    ScrollDown,
    ScrollUp,
}

/// The JavaScript for an interaction. Selector and text go in as JSON
/// string literals, so a quote or a backslash in them can't break out.
pub fn interact_script(kind: Interact, selector: &str, text: &str) -> String {
    let sel = serde_json::to_string(selector).unwrap_or_else(|_| "\"\"".into());
    let txt = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
    match kind {
        Interact::Click => format!(
            "(() => {{ const el = document.querySelector({sel}); if (!el) return 'not found'; \
             el.scrollIntoView({{ block: 'center', behavior: 'instant' }}); el.click(); return 'clicked'; }})()"
        ),
        Interact::Type => format!(
            "(() => {{ const el = document.querySelector({sel}); if (!el) return 'not found'; \
             el.scrollIntoView({{ block: 'center', behavior: 'instant' }}); el.focus(); \
             const proto = el instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype; \
             const setter = Object.getOwnPropertyDescriptor(proto, 'value'); \
             if (setter && setter.set) {{ setter.set.call(el, {txt}); }} else {{ el.value = {txt}; }} \
             el.dispatchEvent(new Event('input', {{ bubbles: true }})); \
             el.dispatchEvent(new Event('change', {{ bubbles: true }})); \
             return 'typed'; }})()"
        ),
        Interact::ScrollDown => {
            "(() => { window.scrollBy({ top: window.innerHeight * 0.9, behavior: 'instant' }); return 'scrolled'; })()".to_string()
        }
        Interact::ScrollUp => {
            "(() => { window.scrollBy({ top: -window.innerHeight * 0.9, behavior: 'instant' }); return 'scrolled'; })()".to_string()
        }
    }
}

/// Read an interaction's answer: the page says what it did, or that it
/// found nothing to do it to.
pub fn interact_response(raw: &str) -> Response {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(s)) if s == "not found" => {
            Response::err("nothing on the page matches that selector")
        }
        Ok(Value::String(s)) => Response::ok(Value::String(s)),
        _ => Response::err("the page gave nothing readable"),
    }
}

/// Turn WebView2's JSON-encoded script result into the answer.
pub fn page_response(kind: PageRead, raw: &str) -> Response {
    match serde_json::from_str::<Value>(raw) {
        Ok(Value::String(s)) if kind != PageRead::Links => Response::ok(Value::String(s)),
        Ok(v @ Value::Array(_)) if kind == PageRead::Links => Response::ok(v),
        _ => Response::err("the page gave nothing readable"),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub data: Value,
}

impl Response {
    pub fn ok(data: Value) -> Self {
        Self {
            ok: true,
            error: None,
            data,
        }
    }

    pub fn err(message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(message.into()),
            data: Value::Null,
        }
    }
}

/// One JSON object per line, both ways.
pub fn encode_line<T: Serialize>(value: &T) -> String {
    let mut line = serde_json::to_string(value).unwrap_or_else(|_| "{}".into());
    line.push('\n');
    line
}

pub fn decode_request(line: &str) -> Result<Request, String> {
    serde_json::from_str::<Request>(line.trim()).map_err(|e| format!("not a request: {e}"))
}

// ----------------------------------------------------------------------
// The socket
// ----------------------------------------------------------------------

/// Where the browser listens and the secret it expects, kept beside the other
/// data files. The agent side reads it to connect.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ControlInfo {
    pub port: u16,
    pub token: String,
}

impl ControlInfo {
    pub fn path(dir: &std::path::Path) -> std::path::PathBuf {
        dir.join("control.json")
    }

    pub fn load(dir: &std::path::Path) -> Option<Self> {
        let text = std::fs::read_to_string(Self::path(dir)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(Self::path(dir), serde_json::to_string_pretty(self)?)
    }
}

/// Do two secrets match? Compared without an early exit, so the time taken
/// doesn't depend on where they differ.
pub fn token_ok(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

/// The agent side of the socket: one request and one answer per line.
pub struct ControlClient {
    reader: BufReader<TcpStream>,
    writer: TcpStream,
}

impl ControlClient {
    pub fn connect(info: &ControlInfo) -> std::io::Result<Self> {
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], info.port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
        let writer = stream.try_clone()?;
        let mut client = Self {
            reader: BufReader::new(stream),
            writer,
        };
        // The token goes first, so the browser can turn strangers away.
        client
            .writer
            .write_all(format!("{}\n", info.token).as_bytes())?;
        Ok(client)
    }

    pub fn request(&mut self, req: &Request) -> std::io::Result<Response> {
        self.writer.write_all(encode_line(req).as_bytes())?;
        self.writer.flush()?;
        let mut line = String::new();
        self.reader.read_line(&mut line)?;
        serde_json::from_str(line.trim())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

/// `inzone.exe --mcp`: speak MCP on stdin/stdout and forward tool calls to
/// the running browser over its control socket.
pub fn mcp_main() -> std::io::Result<()> {
    let dir = crate::store::Store::discover().dir;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut client: Option<ControlClient> = None;
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            writeln!(
                out,
                r#"{{"jsonrpc":"2.0","id":null,"error":{{"code":-32700,"message":"parse error"}}}}"#
            )?;
            out.flush()?;
            continue;
        };
        let mut forward = |req: Request| -> Response {
            // Connect lazily, and once more if the browser restarted.
            for attempt in 0..2 {
                if client.is_none() {
                    let Some(info) = ControlInfo::load(&dir) else {
                        return Response::err("INZONE is not running");
                    };
                    match ControlClient::connect(&info) {
                        Ok(c) => client = Some(c),
                        Err(_) => return Response::err("INZONE is not running"),
                    }
                }
                match client.as_mut().unwrap().request(&req) {
                    Ok(resp) => return resp,
                    Err(_) => {
                        client = None;
                        if attempt == 1 {
                            return Response::err("lost the connection to INZONE");
                        }
                    }
                }
            }
            Response::err("lost the connection to INZONE")
        };
        if let Some(answer) = handle_mcp(&message, &mut forward) {
            writeln!(out, "{answer}")?;
            out.flush()?;
        }
    }
    Ok(())
}

// ----------------------------------------------------------------------
// The MCP side: what `inzone-mcp` says to an agent
// ----------------------------------------------------------------------

pub const MCP_PROTOCOL: &str = "2025-06-18";

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Value,
}

pub fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "list_tabs",
            description: "List the open tabs: id, title, address, and which one is in front.",
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolDef {
            name: "current_url",
            description: "The address and title of the page in front.",
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolDef {
            name: "open_url",
            description: "Open an address (http, https or file) in a new tab. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": { "url": { "type": "string", "description": "The address to open." } },
                "required": ["url"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "switch_tab",
            description: "Bring a tab to the front by its id. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": { "id": { "type": "integer", "description": "The tab id from list_tabs." } },
                "required": ["id"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "close_tab",
            description: "Close a tab by its id. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": { "id": { "type": "integer", "description": "The tab id from list_tabs." } },
                "required": ["id"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "page_title",
            description: "The title of the page in front.",
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolDef {
            name: "page_text",
            description: "The text of the page in front, up to 20000 characters. Asks the person first.",
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolDef {
            name: "list_links",
            description: "The links on the page in front, as text and address. Asks the person first.",
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolDef {
            name: "click_element",
            description: "Click the first element matching a CSS selector on the page in front. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": { "selector": { "type": "string", "description": "A CSS selector, like #submit or a[href^='https']." } },
                "required": ["selector"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "type_text",
            description: "Focus the element matching a selector and type text into it, firing the usual input events. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": {
                    "selector": { "type": "string", "description": "A CSS selector for the field." },
                    "text": { "type": "string", "description": "What to type (2000 characters at most)." }
                },
                "required": ["selector", "text"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "scroll_page",
            description: "Scroll the page in front by about a screen. Asks the person first.",
            schema: json!({
                "type": "object",
                "properties": { "down": { "type": "boolean", "description": "true scrolls down (the default), false up." } },
                "additionalProperties": false
            }),
        },
    ]
}

/// Turn a tool call's name and arguments into a request.
pub fn request_from_tool(name: &str, args: &Value) -> Result<Request, String> {
    let id = |args: &Value| -> Result<u64, String> {
        args.get("id")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "missing integer \"id\"".to_string())
    };
    match name {
        "list_tabs" => Ok(Request::ListTabs),
        "current_url" => Ok(Request::CurrentUrl),
        "open_url" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing string \"url\"".to_string())?;
            Ok(Request::OpenUrl { url: url.to_string() })
        }
        "switch_tab" => Ok(Request::SwitchTab { id: id(args)? }),
        "close_tab" => Ok(Request::CloseTab { id: id(args)? }),
        "page_text" => Ok(Request::PageText),
        "page_title" => Ok(Request::PageTitle),
        "list_links" => Ok(Request::ListLinks),
        "click_element" => Ok(Request::ClickElement {
            selector: args
                .get("selector")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing string \"selector\"".to_string())?
                .to_string(),
        }),
        "type_text" => Ok(Request::TypeText {
            selector: args
                .get("selector")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing string \"selector\"".to_string())?
                .to_string(),
            text: args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "missing string \"text\"".to_string())?
                .to_string(),
        }),
        "scroll_page" => Ok(Request::ScrollPage {
            down: args.get("down").and_then(|v| v.as_bool()).unwrap_or(true),
        }),
        other => Err(format!("unknown tool \"{other}\"")),
    }
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// Answer one JSON-RPC message from an MCP client, or None for a
/// notification. `forward` sends a request to the browser and returns what it
/// said; the bridge supplies it, tests pass a stand-in.
pub fn handle_mcp(
    message: &Value,
    forward: &mut dyn FnMut(Request) -> Response,
) -> Option<Value> {
    let method = message.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = message.get("id").cloned();
    // Notifications have no id and expect no answer.
    let id = id?;
    match method {
        "initialize" => Some(rpc_result(
            id,
            json!({
                "protocolVersion": MCP_PROTOCOL,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "inzone", "version": env!("CARGO_PKG_VERSION") }
            }),
        )),
        "ping" => Some(rpc_result(id, json!({}))),
        "tools/list" => {
            let mut tools: Vec<Value> = tool_defs()
                .into_iter()
                .map(|t| {
                    json!({ "name": t.name, "description": t.description, "inputSchema": t.schema })
                })
                .collect();
            // Whatever the page registered through WebMCP comes after our own.
            let page = forward(Request::PageTools);
            if page.ok {
                if let Value::Array(items) = &page.data {
                    for item in items {
                        let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                        if name.is_empty() {
                            continue;
                        }
                        tools.push(json!({
                            "name": format!("page_{name}"),
                            "description": item
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("A tool the page provides."),
                            "inputSchema": item
                                .get("inputSchema")
                                .cloned()
                                .unwrap_or(json!({ "type": "object" })),
                        }));
                    }
                }
            }
            Some(rpc_result(id, json!({ "tools": tools })))
        }
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            let outcome = if let Some(page_name) = name.strip_prefix("page_") {
                Ok(Request::PageToolCall {
                    name: page_name.to_string(),
                    arguments: args.clone(),
                })
            } else {
                request_from_tool(name, &args)
            }
            .and_then(|req| req.validated())
            .map(|req| forward(req));
            match outcome {
                Ok(response) => {
                    let text = if response.ok {
                        match &response.data {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        }
                    } else {
                        response.error.clone().unwrap_or_else(|| "the browser said no".into())
                    };
                    Some(rpc_result(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": !response.ok
                        }),
                    ))
                }
                Err(err) => Some(rpc_result(
                    id,
                    json!({ "content": [{ "type": "text", "text": err }], "isError": true }),
                )),
            }
        }
        other => Some(rpc_error(id, -32601, &format!("unknown method {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reads_run_without_asking() {
        assert_eq!(consent_for(&Request::ListTabs), Consent::None);
        assert_eq!(consent_for(&Request::CurrentUrl), Consent::None);
        assert_eq!(
            consent_for(&Request::OpenUrl { url: "https://example.com/".into() }),
            Consent::Ask
        );
        assert_eq!(consent_for(&Request::SwitchTab { id: 3 }), Consent::Ask);
        assert_eq!(consent_for(&Request::CloseTab { id: 3 }), Consent::Ask);
        assert_eq!(consent_for(&Request::PageTitle), Consent::None);
        assert_eq!(consent_for(&Request::PageText), Consent::Ask);
        assert_eq!(consent_for(&Request::ListLinks), Consent::Ask);
        assert_eq!(consent_for(&Request::ClickElement { selector: "#a".into() }), Consent::Ask);
        assert_eq!(consent_for(&Request::TypeText { selector: "#a".into(), text: "x".into() }), Consent::Ask);
        assert_eq!(consent_for(&Request::ScrollPage { down: true }), Consent::Ask);
    }

    #[test]
    fn the_agent_gate_can_shut_everything() {
        let read = Request::ListTabs;
        let write = Request::OpenUrl { url: "https://example.com/".into() };
        assert_eq!(gate(true, &read), Gate::Run);
        assert_eq!(gate(true, &write), Gate::Ask);
        assert_eq!(gate(false, &read), Gate::Deny, "off means off, even for reads");
        assert_eq!(gate(false, &write), Gate::Deny);
    }

    #[test]
    fn interactions_are_validated_and_escaped() {
        assert!(Request::ClickElement { selector: "  ".into() }.validated().is_err());
        assert!(Request::ClickElement { selector: "x".repeat(600) }.validated().is_err());
        assert_eq!(
            Request::ClickElement { selector: " #go ".into() }.validated(),
            Ok(Request::ClickElement { selector: "#go".into() })
        );
        assert!(Request::TypeText { selector: "#a".into(), text: "x".repeat(2001) }.validated().is_err());
        assert!(Request::TypeText { selector: "".into(), text: "x".into() }.validated().is_err());

        // A selector with quotes and backslashes goes in as a JSON literal.
        let selector = r#"a[href="x\y"]"#;
        let script = interact_script(Interact::Click, selector, "");
        assert!(script.contains(&serde_json::to_string(selector).unwrap()));
        let text = "line one\nline \"two\" \\ end";
        let script = interact_script(Interact::Type, "#q", text);
        assert!(script.contains(&serde_json::to_string(text).unwrap()));
        assert!(!script.contains("line one\nline"));
        assert!(interact_script(Interact::ScrollDown, "", "").contains("scrollBy"));
        assert!(interact_script(Interact::ScrollUp, "", "").contains("-window.innerHeight"));
    }

    /// The interaction scripts must at least parse. Uses node when it is
    /// installed and stays quiet when it isn't.
    #[test]
    fn interaction_scripts_are_valid_javascript() {
        let scripts = [
            interact_script(Interact::Click, "#a", ""),
            interact_script(Interact::Type, "#q", "hi \"there\" \\ friend"),
            interact_script(Interact::ScrollDown, "", ""),
            interact_script(Interact::ScrollUp, "", ""),
            page_script(PageRead::Text).to_string(),
            page_script(PageRead::Links).to_string(),
        ];
        let dir = std::env::temp_dir().join(format!("inzone-control-js-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, script) in scripts.iter().enumerate() {
            let path = dir.join(format!("s{i}.js"));
            std::fs::write(&path, script).unwrap();
            let out = match std::process::Command::new("node")
                .arg("--check")
                .arg(&path)
                .output()
            {
                Ok(out) => out,
                Err(_) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    return; // node isn't installed; nothing to check against.
                }
            };
            assert!(
                out.status.success(),
                "script {i} doesn't parse:\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn interaction_answers_say_what_happened() {
        assert!(interact_response("\"clicked\"").ok);
        assert!(interact_response("\"typed\"").ok);
        let missing = interact_response("\"not found\"");
        assert!(!missing.ok);
        assert!(missing.error.unwrap().contains("selector"));
        assert!(!interact_response("[]").ok);
        assert!(!interact_response("not json").ok);
    }

    #[test]
    fn page_reads_have_scripts_and_read_their_answers() {
        for kind in [PageRead::Text, PageRead::Title, PageRead::Links] {
            assert!(!page_script(kind).is_empty());
        }
        // WebView2 hands back the JSON of the script's value.
        let title = page_response(PageRead::Title, "\"Example Domain\"");
        assert!(title.ok);
        assert_eq!(title.data, json!("Example Domain"));
        let text = page_response(PageRead::Text, "\"hello\\nworld\"");
        assert_eq!(text.data, json!("hello\nworld"));
        let links = page_response(PageRead::Links, r#"[{"text":"Example","href":"https://example.com/"}]"#);
        assert!(links.ok);
        assert_eq!(links.data[0]["href"], "https://example.com/");
        // Wrong shapes are errors, not guesses.
        assert!(!page_response(PageRead::Text, "null").ok);
        assert!(!page_response(PageRead::Links, "\"a string\"").ok);
        assert!(!page_response(PageRead::Title, "not json").ok);
    }

    #[test]
    fn requests_are_validated() {
        assert_eq!(
            Request::OpenUrl { url: "  https://example.com/x  ".into() }.validated(),
            Ok(Request::OpenUrl { url: "https://example.com/x".into() }),
            "addressed are trimmed"
        );
        assert!(Request::OpenUrl { url: "javascript:alert(1)".into() }.validated().is_err());
        assert!(Request::OpenUrl { url: "   ".into() }.validated().is_err());
        assert!(Request::OpenUrl { url: format!("https://a.test/{}", "x".repeat(5000)) }.validated().is_err());
        assert_eq!(Request::ListTabs.validated(), Ok(Request::ListTabs));
    }

    #[test]
    fn tokens_are_compared_exactly() {
        assert!(token_ok("abc123", "abc123"));
        assert!(!token_ok("abc123", "abc124"));
        assert!(!token_ok("abc", "abc123"));
        assert!(!token_ok("", ""));
        assert!(!token_ok("", "x"));
    }

    #[test]
    fn the_socket_round_trips() {
        use std::io::{BufRead, BufReader, Write};
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = "s3cret";
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line.trim(), token, "the token is checked first");
            line.clear();
            reader.read_line(&mut line).unwrap();
            let req = decode_request(&line).unwrap();
            assert_eq!(req, Request::SwitchTab { id: 4 });
            let resp = Response::ok(json!({ "switched": true }));
            writeln!(writer, "{}", encode_line(&resp).trim_end()).unwrap();
        });
        let info = ControlInfo { port, token: token.into() };
        let mut client = ControlClient::connect(&info).unwrap();
        let resp = client.request(&Request::SwitchTab { id: 4 }).unwrap();
        assert!(resp.ok);
        assert_eq!(resp.data["switched"], true);
        server.join().unwrap();
    }

    #[test]
    fn the_wire_is_one_object_per_line() {
        let line = encode_line(&Request::SwitchTab { id: 9 });
        assert!(line.ends_with('\n'));
        assert_eq!(decode_request(&line), Ok(Request::SwitchTab { id: 9 }));
        assert_eq!(decode_request(r#"{"method":"list_tabs"}"#), Ok(Request::ListTabs));
        assert!(decode_request(r#"{"method":"launch_missiles"}"#).is_err());
        assert!(decode_request("not json").is_err());
        let back: Response = serde_json::from_str(encode_line(&Response::ok(json!({"a": 1}))).trim()).unwrap();
        assert!(back.ok);
        assert_eq!(back.data["a"], 1);
    }

    #[test]
    fn tools_map_to_requests() {
        assert_eq!(request_from_tool("list_tabs", &json!({})), Ok(Request::ListTabs));
        assert_eq!(request_from_tool("current_url", &json!({})), Ok(Request::CurrentUrl));
        assert_eq!(
            request_from_tool("open_url", &json!({ "url": "https://example.com/" })),
            Ok(Request::OpenUrl { url: "https://example.com/".into() })
        );
        assert_eq!(request_from_tool("switch_tab", &json!({ "id": 4 })), Ok(Request::SwitchTab { id: 4 }));
        assert_eq!(request_from_tool("close_tab", &json!({ "id": 5 })), Ok(Request::CloseTab { id: 5 }));
        assert!(request_from_tool("switch_tab", &json!({})).is_err());
        assert!(request_from_tool("switch_tab", &json!({ "id": "four" })).is_err());
        assert!(request_from_tool("nope", &json!({})).is_err());
        // Every advertised tool can actually be called.
        for tool in tool_defs() {
            let args = match tool.name {
                "open_url" => json!({ "url": "https://example.com/" }),
                "switch_tab" | "close_tab" => json!({ "id": 1 }),
                "click_element" => json!({ "selector": "#a" }),
                "type_text" => json!({ "selector": "#a", "text": "hi" }),
                _ => json!({}),
            };
            assert!(request_from_tool(tool.name, &args).is_ok(), "{}", tool.name);
        }
    }

    #[test]
    fn mcp_initialize_list_and_call() {
        let calls = std::cell::RefCell::new(Vec::new());
        let mut forward = |req: Request| {
            calls.borrow_mut().push(req.clone());
            match req {
                Request::ListTabs => Response::ok(json!([{ "id": 1 }])),
                Request::PageTools => Response::ok(json!([
                    { "name": "pick_seat", "description": "Pick a seat", "inputSchema": { "type": "object" } }
                ])),
                _ => Response::err("no"),
            }
        };

        let init = handle_mcp(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }), &mut forward).unwrap();
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL);
        assert!(init["result"]["capabilities"]["tools"].is_object());

        // A notification gets no answer and forwards nothing.
        assert!(handle_mcp(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), &mut forward).is_none());

        let list = handle_mcp(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), &mut forward).unwrap();
        let listed = list["result"]["tools"].as_array().unwrap();
        assert_eq!(listed.len(), tool_defs().len() + 1, "the page's tool is added");
        assert_eq!(listed.last().unwrap()["name"], "page_pick_seat");

        let call = handle_mcp(
            &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "list_tabs", "arguments": {} } }),
            &mut forward,
        )
        .unwrap();
        assert_eq!(call["result"]["isError"], false);
        assert!(call["result"]["content"][0]["text"].as_str().unwrap().contains("\"id\""));
        assert_eq!(*calls.borrow(), vec![Request::PageTools, Request::ListTabs]);

        // A page tool goes to the page, by its own name.
        let page_call = handle_mcp(
            &json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "page_pick_seat", "arguments": { "seat": "A1" } } }),
            &mut forward,
        )
        .unwrap();
        assert_eq!(page_call["result"]["isError"], true);
        assert_eq!(
            calls.borrow().last().unwrap(),
            &Request::PageToolCall { name: "pick_seat".into(), arguments: json!({ "seat": "A1" }) }
        );

        // A tool the browser refuses comes back as an error result.
        let refused = handle_mcp(
            &json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "open_url", "arguments": { "url": "https://example.com/" } } }),
            &mut forward,
        )
        .unwrap();
        assert_eq!(refused["result"]["isError"], true);
        assert_eq!(refused["result"]["content"][0]["text"], "no");

        // Unknown tools and methods are errors, not forwards.
        let bad_tool = handle_mcp(
            &json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "self_destruct", "arguments": {} } }),
            &mut forward,
        )
        .unwrap();
        assert_eq!(bad_tool["result"]["isError"], true);
        let bad_method = handle_mcp(&json!({ "jsonrpc": "2.0", "id": 6, "method": "resources/list" }), &mut forward).unwrap();
        assert_eq!(bad_method["error"]["code"], -32601);
        assert_eq!(calls.borrow().len(), 4);
    }
}
