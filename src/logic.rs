//! Pure address-bar and URL logic, kept free of UI and webview types so it can
//! be tested on its own.

use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SearchEngine {
    #[default]
    Google,
    DuckDuckGo,
    Bing,
    Brave,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 4] = [
        SearchEngine::Google,
        SearchEngine::DuckDuckGo,
        SearchEngine::Bing,
        SearchEngine::Brave,
    ];

    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::Google => "Google",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Bing => "Bing",
            SearchEngine::Brave => "Brave Search",
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let base = match self {
            SearchEngine::Google => "https://www.google.com/search",
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/",
            SearchEngine::Bing => "https://www.bing.com/search",
            SearchEngine::Brave => "https://search.brave.com/search",
        };
        let mut url = Url::parse(base).expect("static search engine URL");
        url.query_pairs_mut().append_pair("q", query);
        url.into()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// A real address to load.
    Url(String),
    /// A few words to hand to the chosen search engine.
    Search(String),
}

/// Decide what the single field means. It takes addresses, local paths, and
/// anything else is a search.
pub fn resolve_input(input: &str, _engine: SearchEngine) -> Option<Resolved> {
    let text = input.trim();
    if text.is_empty() {
        return None;
    }

    if text.eq_ignore_ascii_case("about:blank") {
        return Some(Resolved::Url("about:blank".into()));
    }

    if let Some(path) = windows_path(text) {
        return Some(Resolved::Url(file_url_from_path(path)));
    }

    // Anything with an explicit web/file scheme is taken literally.
    if let Some((scheme, rest)) = text.split_once("://") {
        let scheme = scheme.to_ascii_lowercase();
        if matches!(scheme.as_str(), "http" | "https" | "file") {
            match Url::parse(text) {
                Ok(url) if scheme == "file" || url.host_str().is_some() => {
                    return Some(Resolved::Url(clean_tracking(&url)));
                }
                _ => return Some(Resolved::Search(text.to_string())),
            }
        }
        if !rest.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
        {
            // javascript:, data:, mailto: and friends are never loaded as a page.
            return Some(Resolved::Search(text.to_string()));
        }
    }

    if !text.chars().any(char::is_whitespace) {
        if let Some(url) = address_without_scheme(text) {
            return Some(Resolved::Url(url));
        }
    }

    Some(Resolved::Search(text.to_string()))
}

fn windows_path(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let drive = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    let unc = text.starts_with("\\\\");
    if drive || unc { Some(text) } else { None }
}

fn file_url_from_path(path: &str) -> String {
    let native = path.replace('/', "\\");
    match Url::from_file_path(&native) {
        Ok(url) => url.into(),
        Err(_) => format!("file:///{}", native.trim_start_matches('\\').replace('\\', "/")),
    }
}

/// Turn text with no scheme into an address when it plainly looks like one:
/// localhost, an IP, a host with a port, or a dotted domain with an optional
/// path.
fn address_without_scheme(text: &str) -> Option<String> {
    let authority = text.split(['/', '?', '#']).next().unwrap_or(text);
    if authority.is_empty() {
        return None;
    }
    let (host, port) = split_host_port(authority)?;
    if host.is_empty() {
        return None;
    }
    let is_local = host.eq_ignore_ascii_case("localhost")
        || host.parse::<std::net::Ipv4Addr>().is_ok()
        || (host.starts_with('[') && host.ends_with(']'));
    let dotted = host.contains('.') && !host.starts_with('.') && !host.ends_with('.');
    if !(is_local || dotted || port.is_some()) {
        return None;
    }
    let scheme = if is_local { "http" } else { "https" };
    let candidate = format!("{scheme}://{text}");
    let url = Url::parse(&candidate).ok()?;
    // Reject things that parsed only because of strange userinfo tricks
    // (e.g. "foo@bar" in the authority).
    if url.host_str().is_none() || (!is_local && !url.host_str()?.contains('.')) {
        return None;
    }
    // A trailing dot-only label such as "version.1" is fine as a hostname.
    Some(clean_tracking(&url))
}

fn split_host_port(authority: &str) -> Option<(&str, Option<&str>)> {
    if authority.contains('@') {
        return None;
    }
    if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped.find(']')?;
        let host = &authority[..end + 2];
        let rest = &authority[end + 2..];
        if rest.is_empty() {
            return Some((host, None));
        }
        let port = rest.strip_prefix(':')?;
        if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        return Some((host, Some(port)));
    }
    match authority.rsplit_once(':') {
        Some((host, port)) => {
            if port.is_empty() || !port.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            Some((host, Some(port)))
        }
        None => Some((authority, None)),
    }
}

/// Remove common campaign/tracking parameters, preserving everything else.
pub fn clean_tracking(url: &Url) -> String {
    if !matches!(url.scheme(), "http" | "https") || url.query().is_none() {
        return url.as_str().to_string();
    }
    let mut cleaned = url.clone();
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_tracking_param(&k.to_ascii_lowercase()))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        cleaned.set_query(None);
    } else {
        let mut pairs = cleaned.query_pairs_mut();
        pairs.clear();
        for (k, v) in &kept {
            pairs.append_pair(k, v);
        }
    }
    cleaned.into()
}

fn is_tracking_param(key: &str) -> bool {
    key.starts_with("utm_")
        || matches!(
            key,
            "fbclid" | "gclid" | "dclid" | "gbraid" | "wbraid" | "msclkid" | "yclid" | "twclid"
                | "igshid" | "mc_eid" | "mc_cid" | "mkt_tok" | "vero_id" | "_hsenc" | "_hsmi"
        )
}

/// The hostname (lowercase, without a trailing dot) for an address, if it has one.
pub fn host_of(address: &str) -> Option<String> {
    let url = Url::parse(address).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() { None } else { Some(host) }
}

/// A site groups subdomains the way a person thinks of them:
/// `www.example.co.uk` and `blog.example.co.uk` are both `example.co.uk`.
pub fn site_key(host: &str) -> String {
    let host = host.trim_matches('.').to_ascii_lowercase();
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return host;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return host;
    }
    let last_two = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    let two_part_suffixes = [
        "co.uk", "org.uk", "ac.uk", "gov.uk", "me.uk", "net.uk", "co.jp", "ne.jp", "or.jp",
        "ac.jp", "com.au", "net.au", "org.au", "edu.au", "gov.au", "com.br", "net.br", "org.br",
        "com.cn", "net.cn", "org.cn", "gov.cn", "com.hk", "com.tw", "com.sg", "com.my", "com.id",
        "co.id", "or.id", "ac.id", "go.id", "co.kr", "or.kr", "co.in", "net.in", "org.in",
        "com.mx", "org.mx", "com.ar", "com.tr", "com.co", "com.pe", "com.ve", "co.za",
        "co.nz", "net.nz", "org.nz", "com.ph", "com.vn", "co.th", "com.ua", "com.pl",
        "com.es", "com.pt", "com.ru", "com.sa", "com.eg", "com.pk", "com.bd", "com.ng",
    ];
    if two_part_suffixes.contains(&last_two.as_str()) && labels.len() >= 3 {
        format!("{}.{}", labels[labels.len() - 3], last_two)
    } else {
        last_two
    }
}

/// A readable title for a URL before the page has supplied one.
pub fn title_from_url(address: &str) -> String {
    if address.is_empty() || address == "about:blank" {
        return "New Tab".into();
    }
    if let Ok(url) = Url::parse(address) {
        if url.scheme() == "file" {
            if let Some(name) = url.path_segments().and_then(|mut s| s.next_back()) {
                if !name.is_empty() {
                    return percent_decode(name);
                }
            }
            return "Local file".into();
        }
        if let Some(host) = url.host_str() {
            let host = host.strip_prefix("www.").unwrap_or(host);
            let path = url.path().trim_end_matches('/');
            if path.is_empty() {
                return host.to_string();
            }
            return format!("{host}{path}");
        }
    }
    address.to_string()
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The letter (or first character of a non-Latin title) shown on a tab tile.
pub fn tab_letter(title: &str, address: &str) -> String {
    let source = if title.trim().is_empty() || title == "New Tab" {
        title_from_url(address)
    } else {
        title.to_string()
    };
    let trimmed = source.trim_start_matches(|c: char| !c.is_alphanumeric());
    match trimmed.chars().next() {
        Some(c) => c.to_uppercase().collect(),
        None => "·".into(),
    }
}

/// A stable, quiet tint for a tab's letter tile, chosen from its host so the
/// same site always gets the same colour.
pub fn site_tint(address: &str, dark: bool) -> [u8; 3] {
    let key = host_of(address).map(|h| site_key(&h)).unwrap_or_default();
    let mut hash: u32 = 2166136261;
    for b in key.bytes() {
        hash ^= b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    let hue = (hash % 360) as f32;
    let (s, l) = if dark { (0.38, 0.36) } else { (0.42, 0.86) };
    hsl_to_rgb(hue, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// A parsed proxy setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxySpec {
    /// SOCKSv5 rather than an HTTP CONNECT proxy.
    pub socks: bool,
    pub host: String,
    pub port: String,
}

/// Read the proxy line from Settings: empty means a direct connection,
/// `http://host:port` (or just `host:port`) an HTTP proxy, and
/// `socks5://host:port` a SOCKS one.
pub fn parse_proxy(text: &str) -> Result<Option<ProxySpec>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let (socks, rest) = if let Some(rest) = t.strip_prefix("socks5://").or_else(|| t.strip_prefix("socks://")) {
        (true, rest)
    } else if let Some(rest) = t.strip_prefix("http://") {
        (false, rest)
    } else {
        (false, t)
    };
    let rest = rest.trim_end_matches('/');
    if rest.contains('@') {
        return Err("a proxy that needs a sign-in isn't supported".into());
    }
    if rest.contains('/') {
        return Err("give only host and port, like 127.0.0.1:8080".into());
    }
    let (host, port) = rest
        .rsplit_once(':')
        .ok_or("the proxy needs a port, like 127.0.0.1:8080")?;
    if host.trim().is_empty() {
        return Err("the proxy needs a host".into());
    }
    let port: u16 = port
        .trim()
        .parse()
        .map_err(|_| "the proxy port must be a number".to_string())?;
    if port == 0 {
        return Err("the proxy port must be between 1 and 65535".into());
    }
    Ok(Some(ProxySpec {
        socks,
        host: host.trim().to_string(),
        port: port.to_string(),
    }))
}

/// Whether the browser can load this address as a page: web pages and local
/// files, never script or data URLs.
pub fn is_loadable(url: &str) -> bool {
    matches!(
        url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).as_deref(),
        Some("http" | "https" | "file")
    ) && !url.contains("javascript:")
}

/// True when a host should be considered paused/present for a stored site key.
pub fn site_matches(stored: &str, host: &str) -> bool {
    let host = host.trim_matches('.').to_ascii_lowercase();
    let stored = stored.trim_matches('.').to_ascii_lowercase();
    host == stored || (stored.contains('.') && host.ends_with(&format!(".{stored}")))
}

/// Ad and tracker hosts that are stopped at the network level: the request
/// never leaves the browser, so nothing to render and nothing to slow down.
/// Kept to networks that serve ads or tracking only - never a site's own
/// domain, never a sign-in or CDN host.
pub const TRACKER_HOSTS: &[&str] = &[
    "2mdn.net",
    "adform.net",
    "adnxs.com",
    "adsrvr.org",
    "advertising.com",
    "amazon-adsystem.com",
    "bidswitch.net",
    "casalemedia.com",
    "criteo.com",
    "criteo.net",
    "dotomi.com",
    "doubleclick.net",
    "everesttech.net",
    "google-analytics.com",
    "googleadservices.com",
    "googlesyndication.com",
    "krxd.net",
    "moatads.com",
    "outbrain.com",
    "pubmatic.com",
    "quantserve.com",
    "revcontent.com",
    "rubiconproject.com",
    "scorecardresearch.com",
    "sharethrough.com",
    "smartadserver.com",
    "taboola.com",
    "yieldmo.com",
    "zedo.com",
];

/// Whether a request to this host should be blocked. Subdomains count
/// (`ads.doubleclick.net`), lookalikes do not (`notdoubleclick.net`).
pub fn is_tracker_host(host: &str) -> bool {
    let host = host.trim_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    TRACKER_HOSTS
        .iter()
        .any(|blocked| host == *blocked || host.ends_with(&format!(".{blocked}")))
}

// ----------------------------------------------------------------------
// What the field answers while you type
// ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabBrief {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageBrief {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggKind {
    DirectUrl,
    DirectSearch,
    Tab,
    History,
    Bookmark,
    /// From the search engine's suggestion service.
    Engine,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggTarget {
    Url(String),
    Tab(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub kind: SuggKind,
    pub title: String,
    pub detail: String,
    pub target: SuggTarget,
    /// A private tab, for the row's mark. Never true for history rows:
    /// private tabs leave nothing there.
    pub private: bool,
}

pub struct SuggestInput<'a> {
    pub text: &'a str,
    /// The field is a tab switcher (Ctrl+K).
    pub tab_switch: bool,
    pub engine: SearchEngine,
    /// Suggestions in the field are on in Settings.
    pub suggestions_on: bool,
    pub active_tab: Option<u64>,
    /// Tabs in sidebar order.
    pub tabs: &'a [TabBrief],
    /// Newest first.
    pub history: &'a [PageBrief],
    /// Newest first.
    pub bookmarks: &'a [PageBrief],
    /// What the engine suggested for this same text, if it was asked.
    pub engine_suggestions: &'a [String],
    pub max: usize,
}

fn tokens_of_query(lower: &str) -> Vec<&str> {
    lower.split_whitespace().filter(|t| !t.is_empty()).collect()
}

fn haystack_matches(tokens: &[&str], title: &str, url: &str) -> bool {
    if tokens.is_empty() {
        return true;
    }
    let hay = format!("{} {}", title, url).to_lowercase();
    tokens.iter().all(|tok| hay.contains(tok))
}

/// The rows the field offers for what has been typed: always what Return
/// would do first, then open tabs, then history, then bookmarks, each only
/// once and never more than `max`.
pub fn suggest(input: SuggestInput<'_>) -> Vec<Suggestion> {
    let raw = input.text.trim().to_string();
    let lower = raw.to_lowercase();
    let tokens = tokens_of_query(&lower);
    let mut out: Vec<Suggestion> = Vec::new();
    let mut seen_urls: Vec<String> = Vec::new();

    if input.tab_switch {
        let mut order: Vec<&TabBrief> = input.tabs.iter().collect();
        if tokens.is_empty() {
            // With nothing typed, the tab you are on comes first.
            order.sort_by_key(|t| if Some(t.id) == input.active_tab { 0 } else { 1 });
        }
        for t in order {
            if out.len() >= input.max {
                break;
            }
            if !haystack_matches(&tokens, &t.title, &t.url) {
                continue;
            }
            let detail = if Some(t.id) == input.active_tab {
                crate::i18n::tr("Current tab")
            } else {
                crate::i18n::tr("Switch to tab")
            };
            out.push(Suggestion {
                kind: SuggKind::Tab,
                title: if t.title.trim().is_empty() { "New Tab".into() } else { t.title.clone() },
                detail: detail.into(),
                target: SuggTarget::Tab(t.id),
                private: t.private,
            });
        }
        return out;
    }

    if !raw.is_empty() {
        // The first row is always what Return would do.
        match resolve_input(&raw, input.engine) {
            Some(Resolved::Url(url)) => {
                seen_urls.push(url.clone());
                out.push(Suggestion {
                    kind: SuggKind::DirectUrl,
                    title: raw.clone(),
                    detail: crate::i18n::tr("Open address").into(),
                    target: SuggTarget::Url(url),
                    private: false,
                });
            }
            Some(Resolved::Search(query)) => {
                let url = input.engine.search_url(&query);
                out.push(Suggestion {
                    kind: SuggKind::DirectSearch,
                    title: query,
                    detail: format!("{} {}", crate::i18n::tr("Search with"), input.engine.name()),
                    target: SuggTarget::Url(url),
                    private: false,
                });
            }
            None => {}
        }
    }

    if !input.suggestions_on || tokens.is_empty() {
        return out;
    }

    for t in input.tabs {
        if out.len() >= input.max {
            break;
        }
        if Some(t.id) == input.active_tab || (t.url.is_empty() && t.title == "New Tab") {
            continue;
        }
        if !haystack_matches(&tokens, &t.title, &t.url) {
            continue;
        }
        // The same address in history or bookmarks would just repeat this row.
        seen_urls.push(t.url.clone());
        out.push(Suggestion {
            kind: SuggKind::Tab,
            title: t.title.clone(),
            detail: crate::i18n::tr("Switch to tab").into(),
            target: SuggTarget::Tab(t.id),
            private: t.private,
        });
    }

    let mut hist_added = 0;
    for h in input.history {
        if out.len() >= input.max || hist_added >= 4 {
            break;
        }
        if seen_urls.iter().any(|u| u == &h.url) {
            continue;
        }
        if !haystack_matches(&tokens, &h.title, &h.url) {
            continue;
        }
        seen_urls.push(h.url.clone());
        hist_added += 1;
        out.push(Suggestion {
            kind: SuggKind::History,
            title: if h.title.trim().is_empty() {
                title_from_url(&h.url)
            } else {
                h.title.clone()
            },
            detail: title_from_url(&h.url),
            target: SuggTarget::Url(h.url.clone()),
            private: false,
        });
    }

    let mut book_added = 0;
    for b in input.bookmarks {
        if out.len() >= input.max || book_added >= 2 {
            break;
        }
        if seen_urls.iter().any(|u| u == &b.url) {
            continue;
        }
        if !haystack_matches(&tokens, &b.title, &b.url) {
            continue;
        }
        seen_urls.push(b.url.clone());
        book_added += 1;
        out.push(Suggestion {
            kind: SuggKind::Bookmark,
            title: b.title.clone(),
            detail: "Bookmark".into(),
            target: SuggTarget::Url(b.url.clone()),
            private: false,
        });
    }

    // Last, what the engine itself suggests, without repeating a row above.
    for s in input.engine_suggestions {
        if out.len() >= input.max {
            break;
        }
        let title = s.trim();
        if title.is_empty()
            || out
                .iter()
                .any(|r| r.title.eq_ignore_ascii_case(title))
        {
            continue;
        }
        out.push(Suggestion {
            kind: SuggKind::Engine,
            title: title.to_string(),
            detail: format!("{} {}", crate::i18n::tr("Search with"), input.engine.name()),
            target: SuggTarget::Url(input.engine.search_url(title)),
            private: false,
        });
    }

    out
}

/// A small most-recently-used memory of engine suggestions, so retyping a
/// query (or deleting and retyping a letter) costs no network at all.
#[derive(Default)]
pub struct SuggestCache {
    entries: Vec<(String, Vec<String>)>,
    cap: usize,
}

impl SuggestCache {
    pub fn new(cap: usize) -> Self {
        Self {
            entries: Vec::new(),
            cap: cap.max(1),
        }
    }

    /// The suggestions for a query, if they were seen before. A hit moves to
    /// the front, so the least recently used one is evicted first.
    pub fn get(&mut self, query: &str) -> Option<Vec<String>> {
        let at = self.entries.iter().position(|(q, _)| q == query)?;
        let entry = self.entries.remove(at);
        let list = entry.1.clone();
        self.entries.insert(0, entry);
        Some(list)
    }

    pub fn insert(&mut self, query: String, list: Vec<String>) {
        self.entries.retain(|(q, _)| *q != query);
        self.entries.insert(0, (query, list));
        self.entries.truncate(self.cap);
    }

    #[allow(dead_code)] // part of the small cache API, read by tests

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(dead_code)] // part of the small cache API, read by tests
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[allow(dead_code)] // part of the small cache API, read by tests
    pub fn cap(&self) -> usize {
        self.cap
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Whether a partially typed query is safe to send to the search engine's
/// suggestion service. Addresses, paths, emails and long unbroken tokens
/// (keys, passwords) are not: they are private or already a destination.
pub fn suggest_query_allowed(text: &str) -> bool {
    let t = text.trim();
    if t.len() < 2 || t.len() > 200 {
        return false;
    }
    if t.contains("://") || t.contains('@') || t.contains('\\') {
        return false;
    }
    if t.starts_with('/') || t.starts_with('.') {
        return false;
    }
    // A dotted word with no spaces is an address or a file name, not a search.
    if !t.contains(char::is_whitespace) && t.contains('.') {
        return false;
    }
    // One very long unbroken token is more likely a key than a word.
    if t.split_whitespace().map(|w| w.chars().count()).max().unwrap_or(0) > 40 {
        return false;
    }
    true
}

/// The suggestion endpoint for an engine, if it has one we know.
pub fn engine_suggest_url(engine: SearchEngine, query: &str) -> Option<String> {
    let encoded: String =
        url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    match engine {
        SearchEngine::Google => Some(format!(
            "https://suggestqueries.google.com/complete/search?client=firefox&q={encoded}"
        )),
        SearchEngine::DuckDuckGo => {
            Some(format!("https://duckduckgo.com/ac/?q={encoded}"))
        }
        SearchEngine::Bing => Some(format!("https://api.bing.com/osjson.aspx?query={encoded}")),
        // Brave's own OpenSearch descriptor uses this endpoint
        // (search.brave.com/api/suggest); it is rate-limited, so a failure is
        // just "no suggestions".
        SearchEngine::Brave => Some(format!("https://search.brave.com/api/suggest?q={encoded}")),
    }
}

/// Read an engine's suggestion response. The shapes differ: Google and Bing
/// send `[query, [suggestions]]`, DuckDuckGo sends `[{phrase}, …]`.
pub fn parse_engine_suggestions(engine: SearchEngine, body: &str) -> Vec<String> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    match engine {
        SearchEngine::DuckDuckGo => {
            if let Some(items) = value.as_array() {
                for item in items {
                    if let Some(phrase) = item.get("phrase").and_then(|p| p.as_str()) {
                        out.push(phrase.to_string());
                    }
                }
            }
        }
        _ => {
            if let Some(items) = value.get(1).and_then(|v| v.as_array()) {
                for item in items {
                    if let Some(s) = item.as_str() {
                        out.push(s.to_string());
                    }
                }
            }
        }
    }
    out.retain(|s| !s.trim().is_empty());
    out.truncate(6);
    out
}

// ----------------------------------------------------------------------
// Commands: the palette behind a leading ">"
// ----------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandDesc {
    /// Stable id the app maps to an action.
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    /// The key that does the same thing outside the palette, if any.
    pub keys: &'static str,
}

pub const COMMAND_LIMIT: usize = 8;

/// Every command the browser offers, the common ones first.
pub const COMMANDS: &[CommandDesc] = &[
    CommandDesc { id: "new-tab", label: "New tab", hint: "a blank tab", keys: "ctrl+t" },
    CommandDesc { id: "new-private", label: "New private tab", hint: "nothing kept afterwards", keys: "ctrl+shift+n" },
    CommandDesc { id: "close-tab", label: "Close tab", hint: "the one in front", keys: "ctrl+w" },
    CommandDesc { id: "settings", label: "Settings", hint: "themes, search engine, privacy", keys: "ctrl+," },
    CommandDesc { id: "find", label: "Find in page", hint: "words on this page", keys: "ctrl+f" },
    CommandDesc { id: "bookmark", label: "Bookmark this page", hint: "", keys: "ctrl+shift+b" },
    CommandDesc { id: "history", label: "History", hint: "every page you visited", keys: "ctrl+h" },
    CommandDesc { id: "downloads", label: "Downloads", hint: "files you saved", keys: "ctrl+j" },
    CommandDesc { id: "reopen-tab", label: "Reopen closed tab", hint: "", keys: "ctrl+shift+t" },
    CommandDesc { id: "duplicate-tab", label: "Duplicate tab", hint: "", keys: "ctrl+d" },
    CommandDesc { id: "pin-tab", label: "Pin or unpin tab", hint: "shrink it to a tile", keys: "" },
    CommandDesc { id: "reload", label: "Reload", hint: "load the page again", keys: "ctrl+r" },
    CommandDesc { id: "back", label: "Back", hint: "", keys: "alt+left" },
    CommandDesc { id: "forward", label: "Forward", hint: "", keys: "alt+right" },
    CommandDesc { id: "reading", label: "Reading mode", hint: "strip the page to the article", keys: "ctrl+shift+r" },
    CommandDesc { id: "float-video", label: "Float the video", hint: "send it to its own little window", keys: "ctrl+shift+p" },
    CommandDesc { id: "hide", label: "Hide something", hint: "click an element to remove it for good", keys: "ctrl+shift+h" },
    CommandDesc { id: "hidden", label: "What is hidden here", hint: "", keys: "ctrl+shift+u" },
    CommandDesc { id: "bookmarks", label: "Bookmarks", hint: "", keys: "" },
    CommandDesc { id: "import-bookmarks", label: "Import bookmarks", hint: "from another browser's HTML file", keys: "" },
    CommandDesc { id: "export-bookmarks", label: "Export bookmarks", hint: "to an HTML file", keys: "" },
    CommandDesc { id: "new-workspace", label: "New workspace", hint: "a fresh group of tabs", keys: "" },
    CommandDesc { id: "next-workspace", label: "Next workspace", hint: "", keys: "" },
    CommandDesc { id: "close-workspace", label: "Close workspace", hint: "its tabs move next door", keys: "" },
    CommandDesc { id: "theme-light", label: "Theme: Light", hint: "", keys: "" },
    CommandDesc { id: "theme-dark", label: "Theme: Dark", hint: "", keys: "" },
    CommandDesc { id: "theme-system", label: "Theme: System", hint: "follow Windows", keys: "" },
    CommandDesc { id: "zoom-in", label: "Zoom in", hint: "", keys: "ctrl++" },
    CommandDesc { id: "zoom-out", label: "Zoom out", hint: "", keys: "ctrl+-" },
    CommandDesc { id: "zoom-reset", label: "Zoom reset", hint: "", keys: "ctrl+0" },
    CommandDesc { id: "toggle-sidebar", label: "Fold the column", hint: "", keys: "ctrl+s" },
    CommandDesc { id: "downloads-folder", label: "Open downloads folder", hint: "", keys: "" },
    CommandDesc { id: "copy-address", label: "Copy address", hint: "", keys: "ctrl+shift+c" },
    CommandDesc { id: "install-update", label: "Install update", hint: "when one has been found", keys: "" },
    CommandDesc { id: "reload-filters", label: "Reload filter lists", hint: "from the Filters folder", keys: "" },
    CommandDesc { id: "update-filter-lists", label: "Update filter lists", hint: "Brave's and uBlock's, from the mirror", keys: "" },
    CommandDesc { id: "music-view", label: "Music view", hint: "the sound of the page, on a pane", keys: "" },
    CommandDesc { id: "music-card", label: "Music card", hint: "a small player over the page", keys: "" },
    CommandDesc { id: "extensions", label: "Extensions", hint: "open a popup, switch off or update", keys: "" },
    CommandDesc { id: "install-extension", label: "Install extension from link", hint: "a Chrome Web Store link on the clipboard", keys: "" },
    CommandDesc { id: "update-extensions", label: "Update extensions", hint: "check the Chrome Web Store", keys: "" },
    CommandDesc { id: "print-page", label: "Print page", hint: "", keys: "ctrl+p" },
    CommandDesc { id: "toggle-fullscreen", label: "Fullscreen", hint: "", keys: "f11" },
];

/// Whether every word of `tokens` appears in `text`, ignoring case. An empty
/// token list matches everything.
pub fn text_matches_tokens(text: &str, tokens: &[String]) -> bool {
    let lower = text.to_lowercase();
    tokens
        .iter()
        .all(|t| lower.contains(&t.to_lowercase()))
}

/// Read tags out of what was typed: split on commas and spaces, drop a
/// leading `#`, lower-case, skip repeats, keep at most ten of at most 32
/// characters each.
pub fn parse_tags(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split([',', ' ', ';']) {
        let tag = raw.trim().trim_start_matches('#').to_lowercase();
        if tag.is_empty() || tag.chars().count() > 32 || out.contains(&tag) {
            continue;
        }
        out.push(tag);
        if out.len() >= 10 {
            break;
        }
    }
    out
}

/// Whether a bookmark matches a search. The words match title, address or
/// tags; a word starting with `#` must be one of the tags exactly.
pub fn bookmark_matches(title: &str, url: &str, tags: &[String], tokens: &[String]) -> bool {
    let hay = format!("{} {} {}", title, url, tags.join(" ")).to_lowercase();
    tokens.iter().all(|token| {
        let t = token.to_lowercase();
        match t.strip_prefix('#') {
            Some(tag) => tags.iter().any(|x| x == tag),
            None => hay.contains(&t),
        }
    })
}

/// The palette query inside the field's text, if it starts with `>`.
pub fn palette_query(text: &str) -> Option<&str> {
    text.trim_start().strip_prefix('>').map(|q| q.trim_start())
}

/// Commands whose label or hint contains every word typed, at most
/// `COMMAND_LIMIT` of them.
pub fn filter_commands(query: &str) -> Vec<&'static CommandDesc> {
    let tokens: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    COMMANDS
        .iter()
        .filter(|c| {
            let hay = format!(
                "{} {} {} {} {}",
                c.label,
                c.hint,
                c.keys,
                crate::i18n::tr(c.label),
                crate::i18n::tr(c.hint)
            )
            .to_lowercase();
            tokens.iter().all(|t| hay.contains(t))
        })
        .take(COMMAND_LIMIT)
        .collect()
}

/// What pressing Return in the field should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Submit {
    Navigate(String),
    SwitchTo(usize),
    Dismiss,
    Nothing,
}

pub fn submit_action(
    blank_tab: bool,
    tab_switch: bool,
    text: &str,
    picked: usize,
    suggestion_count: usize,
    engine: SearchEngine,
) -> Submit {
    if tab_switch {
        if suggestion_count == 0 {
            return Submit::Nothing;
        }
        return Submit::SwitchTo(picked.min(suggestion_count - 1));
    }
    let raw = text.trim();
    if raw.is_empty() {
        return if blank_tab { Submit::Nothing } else { Submit::Dismiss };
    }
    match resolve_input(raw, engine) {
        Some(Resolved::Url(url)) => Submit::Navigate(url),
        Some(Resolved::Search(query)) => Submit::Navigate(engine.search_url(&query)),
        None => Submit::Nothing,
    }
}

// ----------------------------------------------------------------------
// Bookmarks as HTML
// ----------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedBookmark {
    pub url: String,
    pub title: String,
    /// Folder names from the top level down.
    pub folder: Vec<String>,
}

pub type ExportBookmark = ImportedBookmark;

fn html_unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        match rest.find(';').filter(|end| *end <= 10) {
            Some(end) => {
                let entity = &rest[1..end];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" | "#39" => Some('\''),
                    _ => entity.strip_prefix('#').and_then(|num| {
                        let value = match num.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok(),
                            None => num.parse::<u32>().ok(),
                        };
                        value.and_then(char::from_u32)
                    }),
                };
                match decoded {
                    Some(c) => {
                        out.push(c);
                        rest = &rest[end + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &rest[1..];
                    }
                }
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(pos) = lower[from..].find(name) {
        let at = from + pos;
        let after = tag[at + name.len()..].trim_start();
        if let Some(rest) = after.strip_prefix('=') {
            let rest = rest.trim_start();
            let value = match rest.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let inner = &rest[1..];
                    let end = inner.find(q).unwrap_or(inner.len());
                    inner[..end].to_string()
                }
                _ => {
                    let end = rest
                        .find(|c: char| c.is_whitespace() || c == '>')
                        .unwrap_or(rest.len());
                    rest[..end].to_string()
                }
            };
            return Some(html_unescape(&value));
        }
        from = at + name.len();
    }
    None
}

/// Read a bookmarks HTML file (Chrome, Edge and Firefox all export this
/// shape) into a flat list with folder paths. Only addresses the browser can
/// load are kept.
pub fn parse_bookmarks_html(html: &str) -> Vec<ImportedBookmark> {
    let lower = html.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut stack: Vec<String> = Vec::new();
    let mut dl_is_folder: Vec<bool> = Vec::new();
    let mut pending_folder: Option<String> = None;
    let mut i = 0;
    while i < lower.len() {
        let Some(rel) = lower[i..].find('<') else {
            break;
        };
        let at = i + rel;
        let rest = &lower[at..];
        let rest_orig = &html[at..];
        if rest.starts_with("<a ") || rest.starts_with("<a>") {
            let Some(close) = rest.find("</a>") else {
                break;
            };
            let tag_end = rest[..close].find('>').map(|e| e + 1).unwrap_or(close);
            let tag = &rest_orig[..tag_end];
            let title = html_unescape(&rest_orig[tag_end..close]).trim().to_string();
            if let Some(url) = attr(tag, "href") {
                let loadable = url.starts_with("http://")
                    || url.starts_with("https://")
                    || url.starts_with("file://");
                if loadable {
                    out.push(ImportedBookmark {
                        url,
                        title,
                        folder: stack.clone(),
                    });
                }
            }
            i = at + close + 4;
            continue;
        } else if rest.starts_with("<h3") {
            let Some(close) = rest.find("</h3>") else {
                break;
            };
            let open_end = rest[..close].find('>').map(|e| e + 1).unwrap_or(0);
            let name = html_unescape(rest_orig[open_end..close].trim());
            pending_folder = Some(if name.is_empty() { "Folder".into() } else { name });
            i = at + close + 5;
            continue;
        } else if rest.starts_with("<dl") {
            match pending_folder.take() {
                Some(name) => {
                    stack.push(name);
                    dl_is_folder.push(true);
                }
                None => dl_is_folder.push(false),
            }
            i = at + 3;
            continue;
        } else if rest.starts_with("</dl") {
            if dl_is_folder.pop() == Some(true) {
                stack.pop();
            }
            i = at + 4;
            continue;
        }
        i = at + 1;
    }
    out
}

#[derive(Default)]
struct ExportFolder {
    children: std::collections::BTreeMap<String, ExportFolder>,
    items: Vec<(String, String)>,
}

fn html_escape_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn html_escape_attr(text: &str) -> String {
    html_escape_text(text).replace('"', "&quot;")
}

fn emit_folder(node: &ExportFolder, out: &mut String, depth: usize) {
    let pad = "    ".repeat(depth);
    for (title, url) in &node.items {
        out.push_str(&format!(
            "{pad}<DT><A HREF=\"{}\">{}</A>\n",
            html_escape_attr(url),
            html_escape_text(title)
        ));
    }
    for (name, child) in &node.children {
        out.push_str(&format!(
            "{pad}<DT><H3>{}</H3>\n{pad}<DL><p>\n",
            html_escape_text(name)
        ));
        emit_folder(child, out, depth + 1);
        out.push_str(&format!("{pad}</DL><p>\n"));
    }
}

/// Write bookmarks as the Netscape-style HTML that browsers import.
pub fn bookmarks_html_export(items: &[ExportBookmark]) -> String {
    let mut root = ExportFolder::default();
    for item in items {
        let mut node = &mut root;
        for name in &item.folder {
            node = node.children.entry(name.clone()).or_default();
        }
        node.items.push((item.title.clone(), item.url.clone()));
    }
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    emit_folder(&root, &mut out, 1);
    out.push_str("</DL><p>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_lines_are_read_or_refused() {
        assert_eq!(parse_proxy(""), Ok(None));
        assert_eq!(parse_proxy("   "), Ok(None));
        let http = parse_proxy("http://127.0.0.1:8080/").unwrap().unwrap();
        assert_eq!(http, ProxySpec { socks: false, host: "127.0.0.1".into(), port: "8080".into() });
        let bare = parse_proxy("proxy.local:3128").unwrap().unwrap();
        assert_eq!(bare, ProxySpec { socks: false, host: "proxy.local".into(), port: "3128".into() });
        let socks = parse_proxy("socks5://10.0.0.2:1080").unwrap().unwrap();
        assert!(socks.socks);
        assert_eq!(socks.port, "1080");
        for bad in [
            "127.0.0.1",           // no port
            "127.0.0.1:notaport",  // port isn't a number
            "127.0.0.1:0",         // no port at all
            ":8080",              // no host
            "ftp://x:21",         // not a proxy scheme we know: read as host "ftp" ... rejected by the slash
            "user:pass@host:8080", // sign-in isn't supported
        ] {
            assert!(parse_proxy(bad).is_err(), "{bad} should be refused");
        }
    }

    #[test]
    fn loadable_schemes_are_strict() {
        assert!(is_loadable("https://example.com/"));
        assert!(is_loadable("http://localhost:3000"));
        assert!(is_loadable("file:///C:/a.html"));
        assert!(!is_loadable("javascript:alert(1)"));
        assert!(!is_loadable("mailto:a@b.com"));
        assert!(!is_loadable(""));
        assert!(!is_loadable("https://example.com/javascript:foo"));
    }

    #[test]
    fn plain_domains_become_https_addresses() {
        assert_eq!(
            resolve_input("example.com", SearchEngine::Google),
            Some(Resolved::Url("https://example.com/".into()))
        );
        assert_eq!(
            resolve_input("  example.com/a?b=1 ", SearchEngine::Google),
            Some(Resolved::Url("https://example.com/a?b=1".into()))
        );
    }

    #[test]
    fn local_hosts_use_http() {
        assert_eq!(
            resolve_input("localhost:3000", SearchEngine::Google),
            Some(Resolved::Url("http://localhost:3000/".into()))
        );
        assert_eq!(
            resolve_input("127.0.0.1:8080/x", SearchEngine::Google),
            Some(Resolved::Url("http://127.0.0.1:8080/x".into()))
        );
        assert_eq!(
            resolve_input("192.168.1.4", SearchEngine::Google),
            Some(Resolved::Url("http://192.168.1.4/".into()))
        );
    }

    #[test]
    fn words_are_searched() {
        let resolved = resolve_input("rust browser windows", SearchEngine::DuckDuckGo).unwrap();
        match resolved {
            Resolved::Search(q) => {
                assert_eq!(q, "rust browser windows");
                let url = SearchEngine::DuckDuckGo.search_url(&q);
                assert!(url.starts_with("https://duckduckgo.com/?q=rust+browser"));
            }
            other => panic!("expected a search, got {other:?}"),
        }
    }

    #[test]
    fn explicit_schemes_and_dangerous_schemes() {
        assert_eq!(
            resolve_input("http://neverssl.com", SearchEngine::Google),
            Some(Resolved::Url("http://neverssl.com/".into()))
        );
        assert!(matches!(
            resolve_input("javascript:alert(1)", SearchEngine::Google),
            Some(Resolved::Search(_))
        ));
        assert!(matches!(
            resolve_input("data:text/html,hi", SearchEngine::Google),
            Some(Resolved::Search(_))
        ));
        assert!(matches!(
            resolve_input("mailto:hello@example.com", SearchEngine::Google),
            Some(Resolved::Search(_))
        ));
    }

    #[test]
    fn windows_paths_become_file_urls() {
        assert_eq!(
            resolve_input(r"C:\Users\me\page.html", SearchEngine::Google),
            Some(Resolved::Url("file:///C:/Users/me/page.html".into()))
        );
    }

    #[test]
    fn userinfo_tricks_are_not_treated_as_addresses() {
        assert!(matches!(
            resolve_input("foo@bar.com", SearchEngine::Google),
            Some(Resolved::Search(_))
        ));
    }

    #[test]
    fn tracking_parameters_are_stripped_but_real_ones_kept() {
        let resolved = resolve_input(
            "https://example.com/watch?v=abc&utm_source=x&fbclid=1&t=30#frag",
            SearchEngine::Google,
        );
        assert_eq!(
            resolved,
            Some(Resolved::Url(
                "https://example.com/watch?v=abc&t=30#frag".into()
            ))
        );
        assert_eq!(
            resolve_input("https://example.com/?utm_source=only", SearchEngine::Google),
            Some(Resolved::Url("https://example.com/".into()))
        );
    }

    #[test]
    fn tracker_hosts_match_subdomains_but_not_lookalikes() {
        assert!(is_tracker_host("doubleclick.net"));
        assert!(is_tracker_host("ad.doubleclick.net"));
        assert!(is_tracker_host("AD.DoubleClick.NET."));
        assert!(is_tracker_host("www.googlesyndication.com"));
        assert!(!is_tracker_host("notdoubleclick.net"));
        assert!(!is_tracker_host("doubleclick.net.example.com"));
        assert!(!is_tracker_host("google.com"));
        assert!(!is_tracker_host("example.com"));
        assert!(!is_tracker_host(""));
        // The list never names a whole site or a sign-in host.
        for host in TRACKER_HOSTS {
            assert!(host.contains('.'), "{host} is too broad");
            assert!(!host.starts_with("www."));
        }
    }

    #[test]
    fn site_groups_subdomains_and_two_part_suffixes() {
        assert_eq!(site_key("www.example.com"), "example.com");
        assert_eq!(site_key("a.b.example.co.uk"), "example.co.uk");
        assert_eq!(site_key("localhost"), "localhost");
        assert!(site_matches("example.com", "www.example.com"));
        assert!(!site_matches("example.com", "notexample.com"));
    }

    #[test]
    fn letters_and_titles_are_sensible() {
        assert_eq!(tab_letter("Office Commun", "https://officecommun.com"), "O");
        assert_eq!(tab_letter("New Tab", "https://www.example.com/a"), "E");
        assert_eq!(title_from_url("https://www.example.com/"), "example.com");
        assert_eq!(title_from_url(""), "New Tab");
    }

    #[test]
    fn clean_tracking_leaves_non_http_alone() {
        let url = Url::parse("file:///C:/a.html?utm_source=1").unwrap();
        assert_eq!(clean_tracking(&url), "file:///C:/a.html?utm_source=1");
    }

    fn tab(id: u64, title: &str, url: &str) -> TabBrief {
        TabBrief { id, title: title.into(), url: url.into(), private: false }
    }

    fn page(title: &str, url: &str) -> PageBrief {
        PageBrief { title: title.into(), url: url.into() }
    }

    fn suggest_default<'a>(
        text: &'a str,
        tabs: &'a [TabBrief],
        history: &'a [PageBrief],
        bookmarks: &'a [PageBrief],
    ) -> Vec<Suggestion> {
        suggest(SuggestInput {
            text,
            tab_switch: false,
            engine: SearchEngine::Google,
            suggestions_on: true,
            active_tab: Some(tabs.first().map(|t| t.id).unwrap_or(0)),
            tabs,
            history,
            bookmarks,
            engine_suggestions: &[],
            max: 8,
        })
    }

    #[test]
    fn tab_switch_puts_the_current_tab_first_and_filters() {
        let tabs = vec![
            tab(1, "Example", "https://example.com/"),
            tab(2, "Rust docs", "https://doc.rust-lang.org/"),
            tab(3, "GitHub", "https://github.com/"),
        ];
        let run = |text: &str| {
            suggest(SuggestInput {
                text,
                tab_switch: true,
                engine: SearchEngine::Google,
                suggestions_on: false, // switching never asks the setting
                active_tab: Some(2),
                tabs: &tabs,
                history: &[],
                bookmarks: &[],
                engine_suggestions: &[],
                max: 8,
            })
        };
        let all = run("");
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].target, SuggTarget::Tab(2));
        assert_eq!(all[0].detail, "Current tab");
        assert_eq!(all[1].detail, "Switch to tab");
        let filtered = run("rust");
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].target, SuggTarget::Tab(2));
        assert!(run("nothing like this").is_empty());
        // Tab switching lists tabs only: no direct address row.
        assert!(run("example.com").iter().all(|s| s.kind == SuggKind::Tab));
    }

    #[test]
    fn suggestions_order_dedupe_and_caps() {
        let tabs = vec![
            tab(1, "Active", "https://active.test/"),
            tab(2, "Rust weekly", "https://rustweekly.test/"),
            tab(3, "Blank", ""),
        ];
        let history = vec![
            page("Rust weekly", "https://rustweekly.test/"), // same URL as a tab
            page("Rust history", "https://history.test/rust"),
            page("Rust history 2", "https://history2.test/rust"),
            page("Rust history 3", "https://history3.test/rust"),
            page("Rust history 4", "https://history4.test/rust"),
            page("Rust history 5", "https://history5.test/rust"),
        ];
        let bookmarks = vec![
            page("Rust book", "https://book.test/rust"),
            page("Rust book 2", "https://book2.test/rust"),
            page("Rust book 3", "https://book3.test/rust"),
            page("Rust weekly", "https://rustweekly.test/"),
        ];
        let rows = suggest_default("rust", &tabs, &history, &bookmarks);
        assert_eq!(rows[0].kind, SuggKind::DirectSearch);
        // The open tab with the same URL as a history entry appears once.
        assert_eq!(rows.iter().filter(|r| r.target == SuggTarget::Url("https://rustweekly.test/".into())).count(), 0);
        assert_eq!(rows.iter().filter(|r| r.kind == SuggKind::Tab).count(), 1);
        let hist = rows.iter().filter(|r| r.kind == SuggKind::History).count();
        assert_eq!(hist, 4, "history is capped at four");
        let books = rows.iter().filter(|r| r.kind == SuggKind::Bookmark).count();
        assert_eq!(books, 2, "bookmarks are capped at two");
        assert!(rows.len() <= 8);
    }

    #[test]
    fn suggestions_respect_the_setting_and_address_rows() {
        let tabs: Vec<TabBrief> = vec![
            tab(1, "Active", "https://active.test/"),
            tab(2, "Rust", "https://rust.test/"),
        ];
        let with = suggest_default("rust", &tabs, &[], &[]);
        assert_eq!(with.len(), 2, "the direct row plus the open tab");
        let without = suggest(SuggestInput {
            text: "rust",
            tab_switch: false,
            engine: SearchEngine::Brave,
            suggestions_on: false,
            active_tab: Some(1),
            tabs: &tabs,
            history: &[],
            bookmarks: &[],
            engine_suggestions: &[],
            max: 8,
        });
        assert_eq!(without.len(), 1);
        assert_eq!(without[0].detail, "Search with Brave Search");
        let address = suggest_default("example.com/x", &tabs, &[], &[]);
        assert_eq!(address[0].kind, SuggKind::DirectUrl);
        assert_eq!(address[0].target, SuggTarget::Url("https://example.com/x".into()));
        assert!(suggest_default("", &tabs, &[], &[]).is_empty());
    }

    #[test]
    fn commands_are_unique_and_filterable() {
        let mut ids: Vec<&str> = COMMANDS.iter().map(|c| c.id).collect();
        let count = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), count, "every command id is unique");
        assert!(COMMANDS.len() > COMMAND_LIMIT);

        // The three theme commands, plus Settings (its hint mentions themes).
        let themes = filter_commands("theme");
        let theme_ids: Vec<&str> = themes.iter().map(|c| c.id).collect();
        assert!(theme_ids.contains(&"theme-light"));
        assert!(theme_ids.contains(&"theme-dark"));
        assert!(theme_ids.contains(&"theme-system"));
        assert_eq!(themes.len(), 4);

        let empty = filter_commands("");
        assert_eq!(empty.len(), COMMAND_LIMIT);
        assert_eq!(empty[0].id, "new-tab");

        let by_hint = filter_commands("files saved");
        assert_eq!(by_hint.len(), 1);
        assert_eq!(by_hint[0].id, "downloads");

        let by_key = filter_commands("ctrl+f");
        assert!(by_key.iter().any(|c| c.id == "find"));

        assert!(filter_commands("zzzzz").is_empty());
        assert!(!filter_commands("tab").is_empty());
    }

    #[test]
    fn tags_are_read_and_used_in_searches() {
        assert_eq!(
            parse_tags("Rust, docs #rust  ,,  , toolongtoolongtoolongtoolongtoolong1"),
            vec!["rust", "docs"]
        );
        assert_eq!(parse_tags("a a A b"), vec!["a", "b"]);
        assert!(parse_tags("   ").is_empty());
        assert_eq!(parse_tags(&"x ".repeat(30)).len(), 1);

        let tags = vec!["rust".to_string(), "docs".to_string()];
        let words = |s: &str| -> Vec<String> { s.split_whitespace().map(|x| x.to_string()).collect() };
        assert!(bookmark_matches("The Book", "https://doc.rust-lang.org/", &tags, &words("rust")));
        assert!(bookmark_matches("The Book", "https://x.test/", &tags, &words("book")));
        assert!(bookmark_matches("The Book", "https://x.test/", &tags, &words("#docs")));
        assert!(!bookmark_matches("The Book", "https://x.test/", &tags, &words("#rusty")), "a tag is exact");
        assert!(!bookmark_matches("The Book", "https://x.test/", &tags, &words("rust lang")), "all words must match");
        assert!(bookmark_matches("The Book", "https://x.test/", &tags, &[]));
    }

    #[test]
    fn token_matching_is_case_insensitive_and_all_or_nothing() {
        let tokens = vec!["rust".to_string(), "BROWSER".to_string()];
        assert!(text_matches_tokens("A Rust Browser", &tokens));
        assert!(!text_matches_tokens("A Rust editor", &tokens));
        assert!(text_matches_tokens("anything", &[]));
        assert!(text_matches_tokens("https://Example.com/x", &["example.com".to_string()]));
    }

    #[test]
    fn only_a_leading_angle_bracket_opens_the_palette() {
        assert_eq!(palette_query(">theme"), Some("theme"));
        assert_eq!(palette_query("> theme dark"), Some("theme dark"));
        assert_eq!(palette_query(">"), Some(""));
        assert_eq!(palette_query("   >x"), Some("x"));
        assert_eq!(palette_query("theme"), None);
        assert_eq!(palette_query("https://a.test/?q=x>y"), None);
        assert_eq!(palette_query(""), None);
    }

    #[test]
    fn return_does_the_first_thing() {
        assert_eq!(
            submit_action(true, false, "", 0, 0, SearchEngine::Google),
            Submit::Nothing
        );
        assert_eq!(
            submit_action(false, false, "  ", 0, 0, SearchEngine::Google),
            Submit::Dismiss
        );
        assert_eq!(
            submit_action(true, false, "example.com", 0, 0, SearchEngine::Google),
            Submit::Navigate("https://example.com/".into())
        );
        assert_eq!(
            submit_action(true, false, "quiet browser", 0, 0, SearchEngine::Bing),
            Submit::Navigate("https://www.bing.com/search?q=quiet+browser".into())
        );
        assert_eq!(
            submit_action(true, true, "", 2, 3, SearchEngine::Google),
            Submit::SwitchTo(2)
        );
        assert_eq!(
            submit_action(true, true, "", 9, 3, SearchEngine::Google),
            Submit::SwitchTo(2)
        );
        assert_eq!(
            submit_action(true, true, "", 0, 0, SearchEngine::Google),
            Submit::Nothing
        );
    }

    #[test]
    fn engine_suggestions_come_last_without_repeats() {
        let tabs: Vec<TabBrief> = vec![tab(1, "Active", "https://active.test/")];
        let engine = vec!["rust browser".to_string(), "rust tutorial".to_string()];
        let rows = suggest(SuggestInput {
            text: "rust",
            tab_switch: false,
            engine: SearchEngine::Google,
            suggestions_on: true,
            active_tab: Some(1),
            tabs: &tabs,
            history: &[page("Rust browser", "https://rust.test/")],
            bookmarks: &[],
            engine_suggestions: &engine,
            max: 8,
        });
        // Direct row, history row, then only the engine row that is new.
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.last().unwrap().kind, SuggKind::Engine);
        assert_eq!(rows.last().unwrap().title, "rust tutorial");
    }

    #[test]
    fn the_suggestion_cache_is_a_small_lru() {
        let mut cache = SuggestCache::new(3);
        assert!(cache.get("rust").is_none());
        cache.insert("rust".into(), vec!["rust lang".into()]);
        cache.insert("rust book".into(), vec!["rust book".into()]);
        cache.insert("rust game".into(), vec!["rust game".into()]);
        assert_eq!(cache.len(), 3);
        // A hit comes back and moves to the front.
        assert_eq!(cache.get("rust").unwrap(), vec!["rust lang".to_string()]);
        cache.insert("rust new".into(), vec![]);
        assert_eq!(cache.len(), 3);
        // "rust book" was the least recently used and is gone; "rust" stayed.
        assert!(cache.get("rust book").is_none());
        assert!(cache.get("rust").is_some());
        // The same query again replaces its answer.
        cache.insert("rust".into(), vec!["better".into()]);
        assert_eq!(cache.get("rust").unwrap(), vec!["better".to_string()]);
        assert_eq!(cache.len(), 3);
        cache.clear();
        assert!(cache.is_empty());
    }

    #[test]
    fn queries_that_should_not_leave_the_pc() {
        assert!(suggest_query_allowed("rust browser"));
        assert!(suggest_query_allowed("cara pakai rust"));
        assert!(!suggest_query_allowed("x"));
        assert!(!suggest_query_allowed("example.com"));
        assert!(!suggest_query_allowed(r"C:\Users\me"));
        assert!(!suggest_query_allowed("me@example.com"));
        assert!(!suggest_query_allowed("https://example.com"));
        assert!(!suggest_query_allowed("/etc/hosts"));
        assert!(!suggest_query_allowed(&"A".repeat(60)));
    }

    #[test]
    fn engine_suggestion_payloads_are_read() {
        let google = r#"["rust", ["rust browser", "rust tutorial", ""]]"#;
        assert_eq!(
            parse_engine_suggestions(SearchEngine::Google, google),
            vec!["rust browser", "rust tutorial"]
        );
        let bing = r#"["rust",["rust language","rust game"]]"#;
        assert_eq!(
            parse_engine_suggestions(SearchEngine::Bing, bing),
            vec!["rust language", "rust game"]
        );
        let ddg = r#"[{"phrase":"rust book"},{"phrase":"rust conf"}]"#;
        assert_eq!(
            parse_engine_suggestions(SearchEngine::DuckDuckGo, ddg),
            vec!["rust book", "rust conf"]
        );
        assert!(parse_engine_suggestions(SearchEngine::Google, "not json").is_empty());
        assert!(parse_engine_suggestions(SearchEngine::Google, "[]").is_empty());
        let url = engine_suggest_url(SearchEngine::Google, "rust lang").unwrap();
        assert!(url.contains("q=rust+lang"));
        assert!(engine_suggest_url(SearchEngine::Brave, "x").is_some());
        let brave = engine_suggest_url(SearchEngine::Brave, "x").unwrap();
        assert!(brave.starts_with("https://search.brave.com/api/suggest?q=x"));
        // Brave answers like Google: [query, [suggestions]].
        assert_eq!(
            parse_engine_suggestions(SearchEngine::Brave, r#"["rust",["rust","rust book"]]"#),
            vec!["rust", "rust book"]
        );
    }

    const CHROME_BOOKMARKS: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1700000000" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://example.com/" ADD_DATE="1700000001">Example &amp; friends</A>
        <DT><H3 ADD_DATE="1700000002">Dev</H3>
        <DL><p>
            <DT><A HREF="https://doc.rust-lang.org/" ADD_DATE="1700000003">Rust docs</A>
            <DT><A HREF="javascript:alert(1)">Silly</A>
            <DT><H3>Rust</H3>
            <DL><p>
                <DT><A HREF="https://crates.io/">Crates</A>
            </DL><p>
        </DL><p>
    </DL><p>
    <DT><A HREF="https://top.test/">Top level</A>
</DL><p>
"#;

    #[test]
    fn bookmarks_html_is_read_with_its_folders() {
        let items = parse_bookmarks_html(CHROME_BOOKMARKS);
        assert_eq!(items.len(), 4, "the javascript: link is skipped");
        assert_eq!(items[0].url, "https://example.com/");
        assert_eq!(items[0].title, "Example & friends");
        assert_eq!(items[0].folder, vec!["Bookmarks bar"]);
        assert_eq!(items[1].folder, vec!["Bookmarks bar", "Dev"]);
        assert_eq!(items[2].folder, vec!["Bookmarks bar", "Dev", "Rust"]);
        assert_eq!(items[2].title, "Crates");
        assert_eq!(items[3].folder, Vec::<String>::new());
        assert_eq!(items[3].title, "Top level");
        assert!(parse_bookmarks_html("").is_empty());
        assert!(parse_bookmarks_html("<html>no bookmarks</html>").is_empty());
    }

    #[test]
    fn bookmarks_html_round_trips() {
        let first = parse_bookmarks_html(CHROME_BOOKMARKS);
        let exported = bookmarks_html_export(&first);
        assert!(exported.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        let mut a = first.clone();
        let mut b = parse_bookmarks_html(&exported);
        let key = |x: &ImportedBookmark| (x.folder.join("/"), x.url.clone());
        a.sort_by_key(key);
        b.sort_by_key(key);
        assert_eq!(a, b);
        // Special characters survive both ways.
        let tricky = vec![ImportedBookmark {
            url: "https://a.test/?x=1&y=2".into(),
            title: "A <b> & \"quoted\"".into(),
            folder: vec!["Odd & ends".into()],
        }];
        let html = bookmarks_html_export(&tricky);
        assert_eq!(parse_bookmarks_html(&html), tricky);
    }
}
