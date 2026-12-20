//! A small Adblock-style filter engine: enough of the EasyList syntax to run
//! the lists people already have, without a regex dependency or a scripting
//! engine.
//!
//! Supported: `!` comments, `@@` exceptions, `||host^` / start-anchored
//! `|…` / end-anchored `…|` patterns, `*` wildcards, `^` separators,
//! `$domain=a.com|~b.com`, `$document` rules (skipped: the page itself is
//! never blocked) and the cosmetic rules `host##selector`, `##selector`,
//! `host#@#selector`. Options that narrow by resource type are parsed but
//! ignored: a rule that mentions `$script` still applies to every kind of
//! request, which errs toward blocking more, never less.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetRule {
    pub raw: String,
    pub exception: bool,
    pub host_anchor: bool,
    pub start_anchor: bool,
    pub end_anchor: bool,
    pub pattern: String,
    /// (domain, include): includes must match the page's host, excludes must not.
    pub domains: Vec<(String, bool)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CosmeticRule {
    pub domains: Vec<(String, bool)>,
    pub exception: bool,
    pub selector: String,
}

#[derive(Debug, Clone, Default)]
pub struct FilterSet {
    pub net: Vec<NetRule>,
    pub cosmetic: Vec<CosmeticRule>,
}

/// Anything but letters, digits and `_ - . %`: what `^` stands for.
fn is_separator(b: u8) -> bool {
    !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'%'))
}

/// Match `pattern` at `start` in `text`, honouring `*` and `^`.
fn match_at(text: &[u8], start: usize, pattern: &[u8], end_anchor: bool) -> bool {
    let (mut ti, mut pi) = (start, 0usize);
    let mut star: Option<(usize, usize)> = None;
    loop {
        if pi < pattern.len() {
            match pattern[pi] {
                b'*' => {
                    star = Some((pi + 1, ti));
                    pi += 1;
                    continue;
                }
                b'^' => {
                    if ti < text.len() && is_separator(text[ti]) {
                        pi += 1;
                        ti += 1;
                        continue;
                    }
                    if ti == text.len() {
                        pi += 1;
                        continue;
                    }
                }
                c => {
                    if ti < text.len() && c == text[ti] {
                        pi += 1;
                        ti += 1;
                        continue;
                    }
                }
            }
        } else if !end_anchor || ti == text.len() {
            return true;
        }
        match star {
            Some((sp, st)) if st < text.len() => {
                star = Some((sp, st + 1));
                pi = sp;
                ti = st + 1;
            }
            _ => return false,
        }
    }
}

fn domain_matches(pattern: &str, host: &str) -> bool {
    let p = pattern.trim_matches('.').to_ascii_lowercase();
    let h = host.trim_matches('.').to_ascii_lowercase();
    h == p || h.ends_with(&format!(".{p}"))
}

fn domains_allow(domains: &[(String, bool)], host: &str) -> bool {
    if domains.is_empty() {
        return true;
    }
    let included = domains
        .iter()
        .filter(|(_, inc)| *inc)
        .any(|(d, _)| domain_matches(d, host));
    let excluded = domains
        .iter()
        .filter(|(_, inc)| !*inc)
        .any(|(d, _)| domain_matches(d, host));
    let has_includes = domains.iter().any(|(_, inc)| *inc);
    !excluded && (!has_includes || included)
}

impl NetRule {
    /// Whether this rule's pattern matches the request URL.
    fn matches_url(&self, url: &str) -> bool {
        let url_bytes = url.as_bytes();
        let pattern = self.pattern.as_bytes();
        if self.pattern.is_empty() {
            return false;
        }
        if !self.host_anchor && !self.start_anchor {
            for start in 0..=url_bytes.len() {
                if match_at(url_bytes, start, pattern, self.end_anchor) {
                    return true;
                }
            }
            return false;
        }
        if self.start_anchor {
            return match_at(url_bytes, 0, pattern, self.end_anchor);
        }
        // || matches at the start of the host or of any of its labels.
        let host_start = url.find("://").map(|i| i + 3).unwrap_or(0);
        let host_end = url[host_start..]
            .find(['/', '?', '#'])
            .map(|i| host_start + i)
            .unwrap_or(url.len());
        let mut starts = vec![host_start];
        for (i, b) in url.as_bytes()[host_start..host_end].iter().enumerate() {
            if *b == b'.' {
                starts.push(host_start + i + 1);
            }
        }
        starts
            .into_iter()
            .any(|s| match_at(url_bytes, s, pattern, self.end_anchor))
    }

    pub fn applies(&self, url: &str, page_host: &str) -> bool {
        domains_allow(&self.domains, page_host) && self.matches_url(url)
    }
}

impl CosmeticRule {
    pub fn applies_to(&self, host: &str) -> bool {
        domains_allow(&self.domains, host)
    }
}

fn parse_domains(text: &str) -> Vec<(String, bool)> {
    text.split(',')
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .map(|part| match part.strip_prefix('~') {
            Some(rest) => (rest.to_ascii_lowercase(), false),
            None => (part.to_ascii_lowercase(), true),
        })
        .collect()
}

impl FilterSet {
    pub fn parse(text: &str) -> Self {
        let mut set = FilterSet::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('!') || line.starts_with('[') {
                continue;
            }
            // Cosmetic rules have a '#' in their middle.
            if let Some(hash) = line.find('#') {
                let rest = &line[hash..];
                let (exception, after) = if let Some(r) = rest.strip_prefix("#@#") {
                    (true, r)
                } else if let Some(r) = rest.strip_prefix("##") {
                    (false, r)
                } else {
                    // #?#, #$# and friends are not supported: leave them.
                    continue;
                };
                let selector = after.trim();
                if selector.is_empty() {
                    continue;
                }
                set.cosmetic.push(CosmeticRule {
                    domains: parse_domains(&line[..hash]),
                    exception,
                    selector: selector.to_string(),
                });
                continue;
            }
            let mut rule_text = line;
            let mut exception = false;
            if let Some(rest) = rule_text.strip_prefix("@@") {
                exception = true;
                rule_text = rest;
            }
            // Options come after the last '$' (a pattern rarely has one).
            let mut domains: Vec<(String, bool)> = Vec::new();
            let mut skip = false;
            if let Some(dollar) = rule_text.rfind('$') {
                let options = &rule_text[dollar + 1..];
                if !options.contains('/') {
                    for option in options.split(',') {
                        let option = option.trim();
                        if option == "document" {
                            // Never block the page itself.
                            skip = true;
                        } else if let Some(list) = option.strip_prefix("domain=") {
                            domains = parse_domains(list);
                        }
                    }
                    rule_text = &rule_text[..dollar];
                }
            }
            if skip {
                continue;
            }
            let mut pattern = rule_text;
            let mut host_anchor = false;
            let mut start_anchor = false;
            let mut end_anchor = false;
            if let Some(rest) = pattern.strip_prefix("||") {
                host_anchor = true;
                pattern = rest;
            } else if let Some(rest) = pattern.strip_prefix('|') {
                start_anchor = true;
                pattern = rest;
            }
            if let Some(rest) = pattern.strip_suffix('|') {
                end_anchor = true;
                pattern = rest;
            }
            if pattern.is_empty() {
                continue;
            }
            set.net.push(NetRule {
                raw: line.to_string(),
                exception,
                host_anchor,
                start_anchor,
                end_anchor,
                pattern: pattern.to_string(),
                domains,
            });
        }
        set
    }

    pub fn is_empty(&self) -> bool {
        self.net.is_empty() && self.cosmetic.is_empty()
    }

    pub fn rule_count(&self) -> usize {
        self.net.len() + self.cosmetic.len()
    }

    /// Whether a request to `url` made by a page on `page_host` is blocked.
    /// An exception anywhere wins over any block.
    pub fn blocks(&self, url: &str, page_host: &str) -> bool {
        let mut blocked = false;
        for rule in &self.net {
            if !rule.applies(url, page_host) {
                continue;
            }
            if rule.exception {
                return false;
            }
            blocked = true;
        }
        blocked
    }

    /// The extra selectors to hide on a host, exceptions applied.
    pub fn cosmetic_for(&self, host: &str) -> Vec<String> {
        let mut hide: Vec<String> = Vec::new();
        let mut except: Vec<String> = Vec::new();
        for rule in &self.cosmetic {
            if !rule.applies_to(host) {
                continue;
            }
            if rule.exception {
                except.push(rule.selector.clone());
            } else if !hide.contains(&rule.selector) {
                hide.push(rule.selector.clone());
            }
        }
        hide.retain(|s| !except.contains(s));
        hide.truncate(300);
        hide
    }
}

/// Read every `.txt` file in a folder as one filter list, in name order.
pub fn load_folder(dir: &std::path::Path) -> FilterSet {
    let mut text = String::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut paths: Vec<std::path::PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .map(|x| x.eq_ignore_ascii_case("txt"))
                        .unwrap_or(false)
            })
            .collect();
        paths.sort();
        for path in paths {
            if let Ok(part) = std::fs::read_to_string(&path) {
                text.push_str(&part);
                text.push('\n');
            }
        }
    }
    FilterSet::parse(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
! Title: a small list
[Adblock Plus 2.0]
||doubleclick.net^
||ads.example.com/script.js
@@||ads.example.com/allowed^
|https://tracker.test/pixel
/path/ad-banner.
&utm_campaign=ads|
||shop.test^$domain=shop.test
||sponsor.test^$domain=~friend.test
||third.test^*banner
##.global-ad
example.com##.site-ad
example.com#@#.site-ad
~example.com,news.test##.news-ad
example.com#?#.unsupported
"#;

    #[test]
    fn rules_are_parsed_with_their_anchors_and_options() {
        let set = FilterSet::parse(SAMPLE);
        assert_eq!(
            set.cosmetic.len(),
            4,
            "global, site, site exception and news; #?# is not supported"
        );
        let host = set.net.iter().find(|r| r.raw == "||doubleclick.net^").unwrap();
        assert!(host.host_anchor);
        assert!(!host.exception);
        assert_eq!(host.pattern, "doubleclick.net^");
        let exact = set.net.iter().find(|r| r.raw == "|https://tracker.test/pixel").unwrap();
        assert!(exact.start_anchor);
        let end = set.net.iter().find(|r| r.raw == "&utm_campaign=ads|").unwrap();
        assert!(end.end_anchor);
        let with_domain = set.net.iter().find(|r| r.raw.contains("$domain=shop.test")).unwrap();
        assert_eq!(with_domain.domains, vec![("shop.test".to_string(), true)]);
        let excluded = set.net.iter().find(|r| r.raw.contains("$domain=~friend.test")).unwrap();
        assert_eq!(excluded.domains, vec![("friend.test".to_string(), false)]);
        // A $document rule would block the page itself, so it is dropped.
        let doc = FilterSet::parse("||example.com^$document");
        assert!(doc.net.is_empty());
    }

    #[test]
    fn requests_are_blocked_by_anchor_wildcard_and_separator() {
        let set = FilterSet::parse(SAMPLE);
        assert!(set.blocks("https://ad.doubleclick.net/track", "news.test"));
        assert!(set.blocks("https://doubleclick.net/", "news.test"));
        // No end anchor: a prefix matches, query string and all.
        assert!(set.blocks("https://ads.example.com/script.js", "news.test"));
        assert!(set.blocks("https://ads.example.com/script.js?x", "news.test"));
        assert!(!set.blocks("https://ads.example.com/other.js", "news.test"));
        // Exceptions win.
        assert!(!set.blocks("https://ads.example.com/allowed/thing", "news.test"));
        // Start and end anchors.
        assert!(set.blocks("https://tracker.test/pixel.gif", "news.test"));
        assert!(!set.blocks("http://tracker.test/pixel.gif", "news.test"));
        assert!(set.blocks("https://x.test/path/ad-banner.png", "news.test"));
        assert!(set.blocks("https://x.test/?a=1&utm_campaign=ads", "news.test"));
        assert!(!set.blocks("https://x.test/?a=1&utm_campaign=ads&more", "news.test"));
        // Wildcards.
        assert!(set.blocks("https://third.test/a/banner", "news.test"));
        assert!(!set.blocks("https://third.test/a/other", "news.test"));
        // Nothing matches an unrelated request.
        assert!(!set.blocks("https://docs.rs/serde", "news.test"));
    }

    #[test]
    fn domain_options_scope_rules_to_pages() {
        let set = FilterSet::parse(SAMPLE);
        assert!(set.blocks("https://shop.test/x", "shop.test"), "include matches");
        assert!(!set.blocks("https://shop.test/x", "other.test"), "include scopes");
        assert!(!set.blocks("https://sponsor.test/x", "friend.test"), "exclude scopes");
        assert!(set.blocks("https://sponsor.test/x", "other.test"));
    }

    #[test]
    fn cosmetic_rules_are_per_site_with_exceptions() {
        let set = FilterSet::parse(SAMPLE);
        assert_eq!(set.cosmetic_for("example.com"), vec![".global-ad"]);
        assert_eq!(set.cosmetic_for("news.test"), vec![".global-ad", ".news-ad"]);
        assert_eq!(set.cosmetic_for("other.test"), vec![".global-ad"]);
        assert!(set.cosmetic_for("sub.example.com").contains(&".global-ad".to_string()));
    }

    #[test]
    fn a_folder_loads_in_name_order_and_ignores_junk() {
        let dir = std::env::temp_dir().join(format!("inzone-filters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.txt"), "||b.test^\n").unwrap();
        std::fs::write(dir.join("a.txt"), "||a.test^\n").unwrap();
        std::fs::write(dir.join("notes.md"), "||ignored.test^\n").unwrap();
        let set = load_folder(&dir);
        assert_eq!(set.net.len(), 2);
        assert!(set.blocks("https://a.test/x", "page.test"));
        assert!(set.blocks("https://b.test/x", "page.test"));
        assert!(!set.blocks("https://ignored.test/x", "page.test"));
        assert!(load_folder(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_matcher_handles_separators_at_the_end() {
        // "^" matches a separator or the end of the URL.
        let at = "https://".len();
        assert!(match_at(b"https://a.test", at, b"a.test^", false));
        assert!(match_at(b"https://a.test/x", at, b"a.test^", false));
        assert!(!match_at(b"https://a.testx", at, b"a.test^", false));
        // A star can give back characters to satisfy what follows.
        assert!(match_at(b"abc-banner", 0, b"*-banner", true));
        assert!(!match_at(b"abc-banner-extra", 0, b"*-banner", true));
        assert!(match_at(b"abc-banner-extra", 0, b"*-banner", false));
    }
}
