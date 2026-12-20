//! The scriptlets filter lists call with `+js(...)`, written here rather than
//! copied from another blocker: small functions under the names uBlock
//! Origin's lists use, so Brave's engine can resolve them.
//!
//! A resource is a named JavaScript function; the engine invokes it with the
//! arguments from the filter, once per page, and only when a list asks.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;

use adblock::resources::{MimeType, Resource, ResourceType};

/// The scriptlets INZONE writes itself.
pub fn resources() -> Vec<Resource> {
    vec![
        resource("json-prune.js", &source(JSON_PRUNE)),
        resource("json-prune-fetch-response.js", &source(JSON_PRUNE_FETCH)),
        resource("json-prune-xhr-response.js", &source(JSON_PRUNE_XHR)),
    ]
}

/// Brave's own scriptlet bundle when it has been downloaded into the data
/// folder, as `>update filter lists` does. Empty otherwise: our own
/// implementations still cover the common ones.
pub fn brave_resources(dir: &std::path::Path) -> Vec<Resource> {
    let Ok(text) = std::fs::read_to_string(dir.join(BRAVE_RESOURCES_FILE)) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Brave's compiled scriptlet bundle, as fetched into the data folder.
pub const BRAVE_RESOURCES_FILE: &str = "brave-resources.json";

fn resource(name: &str, content: &str) -> Resource {
    Resource {
        name: name.to_string(),
        aliases: Vec::new(),
        kind: ResourceType::Mime(MimeType::ApplicationJavascript),
        content: BASE64_STANDARD.encode(content),
        dependencies: Vec::new(),
        permission: Default::default(),
    }
}

/// Walk space-separated property paths of a parsed object and delete what they
/// point at. `[-]` means every array element.
const WALK: &str = r#"
  const prunePaths = (props || '').trim().split(/\s+/).filter((a) => a && a !== 'important' && a !== 'legacyImportant');
  const prune = (obj) => {
    for (const path of prunePaths) {
      const parts = path.split('.');
      const walk = (node, i) => {
        if (!node || typeof node !== 'object') return;
        const part = parts[i];
        if (part === '[-]') {
          if (Array.isArray(node)) for (const item of node) walk(item, i + 1);
          return;
        }
        if (i === parts.length - 1) {
          try { delete node[part] } catch (e) {}
          return;
        }
        const next = node[part];
        if (Array.isArray(next)) for (const item of next) walk(item, i + 1);
        else walk(next, i + 1);
      };
      walk(obj, 0);
    }
  };
"#;

/// `json-prune, prop.path other.path ...` - prune whatever the page parses.
const JSON_PRUNE: &str = r#"function jsonPrune(props) {
  if (!props) return;
  if (window.__jsonPruneOn) return;
  window.__jsonPruneOn = true;
  WALK_HERE
  const parse = JSON.parse;
  JSON.parse = function (...args) {
    const out = parse.apply(this, args);
    try { prune(out) } catch (e) {}
    return out;
  };
}"#;

/// `json-prune-fetch-response, props, required, excluded, propsToMatch, pattern`
/// - prune a fetch response's JSON, for matching URLs only. The response is
/// handed on as a proxy, so status, headers and body type stay the page's own.
const JSON_PRUNE_FETCH: &str = r#"function jsonPruneFetchResponse(props, required, excluded, ...rest) {
  if (!props || window.__jsonPruneFetchOn) return;
  window.__jsonPruneFetchOn = true;
  WALK_HERE
  const wanted = rest.filter((a) => a && a !== 'propsToMatch').pop();
  const matches = (url) => {
    if (!wanted) return true;
    const m = String(wanted).match(/^\/(.*)\/([a-z]*)$/);
    try { return m ? new RegExp(m[1], m[2]).test(url) : url.indexOf(wanted) !== -1; } catch (e) { return false; }
  };
  const fetch_ = window.fetch;
  window.fetch = function (...args) {
    const url = typeof args[0] === 'string' ? args[0] : (args[0] && args[0].url) || '';
    const answer = fetch_.apply(this, args);
    if (!matches(url)) return answer;
    return answer.then((resp) => {
      try {
        return new Proxy(resp, {
          get(target, prop) {
            if (prop === 'json') {
              return async () => { const data = await target.clone().json(); try { prune(data) } catch (e) {} return data; };
            }
            if (prop === 'text') {
              return async () => {
                const text = await target.clone().text();
                try { const data = JSON.parse(text); prune(data); return JSON.stringify(data); } catch (e) { return text; }
              };
            }
            const value = target[prop];
            return typeof value === 'function' ? value.bind(target) : value;
          },
        });
      } catch (e) {
        return resp;
      }
    });
  };
}"#;

/// `json-prune-xhr-response, props, required, excluded, propsToMatch, pattern`
/// - the same pruning for XHR replies, by URL.
const JSON_PRUNE_XHR: &str = r#"function jsonPruneXhrResponse(props, required, excluded, ...rest) {
  if (!props || window.__jsonPruneXhrOn) return;
  window.__jsonPruneXhrOn = true;
  WALK_HERE
  const wanted = rest.filter((a) => a && a !== 'propsToMatch').pop();
  const matches = (url) => {
    if (!wanted) return true;
    const m = String(wanted).match(/^\/(.*)\/([a-z]*)$/);
    try { return m ? new RegExp(m[1], m[2]).test(url) : url.indexOf(wanted) !== -1; } catch (e) { return false; }
  };
  const open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (method, url) {
    try { this.__searchUrl = String(url || ''); } catch (e) {}
    return open.apply(this, arguments);
  };
  const text = Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype, 'responseText');
  if (text && text.get) {
    Object.defineProperty(XMLHttpRequest.prototype, 'responseText', {
      configurable: true,
      get() {
        const raw = text.get.call(this);
        if (this.__searchUrl && matches(this.__searchUrl) && typeof raw === 'string') {
          try { const data = JSON.parse(raw); prune(data); return JSON.stringify(data); } catch (e) {}
        }
        return raw;
      },
    });
  }
  const response = Object.getOwnPropertyDescriptor(XMLHttpRequest.prototype, 'response');
  if (response && response.get) {
    Object.defineProperty(XMLHttpRequest.prototype, 'response', {
      configurable: true,
      get() {
        const raw = response.get.call(this);
        if (this.__searchUrl && matches(this.__searchUrl)) {
          try {
            if (raw && typeof raw === 'object') { prune(raw); }
            else if (typeof raw === 'string') { const data = JSON.parse(raw); prune(data); return data; }
          } catch (e) {}
        }
        return raw;
      },
    });
  }
}"#;

fn source(template: &str) -> String {
    template.replace("WALK_HERE", WALK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_resource_is_a_named_function() {
        for r in resources() {
            assert!(r.name.ends_with(".js"), "{} is a JS resource", r.name);
            let code = BASE64_STANDARD.decode(&r.content).unwrap();
            let code = String::from_utf8(code).unwrap();
            assert!(code.contains("function "), "{} defines a function", r.name);
            assert!(!code.contains("WALK_HERE"), "{} has its shared part", r.name);
        }
    }

    #[test]
    fn the_shared_walk_is_in_both() {
        let prune = source(JSON_PRUNE);
        let fetch = source(JSON_PRUNE_FETCH);
        assert!(prune.contains("const prune ="));
        assert!(fetch.contains("const prune ="));
        assert!(fetch.contains("new Proxy(resp"));
    }

    #[test]
    #[ignore = "needs Brave's downloaded resource bundle"]
    fn the_real_brave_bundle_parses() {
        let dir = std::path::PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"))
            .join("INZONE")
            .join("Filters");
        let brave = brave_resources(&dir);
        assert!(brave.len() > 50, "the bundle has many scriptlets, got {}", brave.len());
        assert!(brave.iter().any(|r| r.name == "brave-youtube-theater-fix.js"));
    }

    #[test]
    fn brave_resources_load_when_present() {
        let dir = std::env::temp_dir().join(format!("inzone-scriptlets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(brave_resources(&dir).is_empty(), "nothing downloaded yet");
        let one = vec![resource("brave-test.js", "function braveTest() {}")];
        std::fs::write(
            dir.join(BRAVE_RESOURCES_FILE),
            serde_json::to_string(&one).unwrap(),
        )
        .unwrap();
        let loaded = brave_resources(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "brave-test.js");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
