//! The scriptlets filter lists call with `+js(...)`, written here rather than
//! copied from another blocker: small functions under the names uBlock
//! Origin's lists use, so Brave's engine can resolve them.
//!
//! A resource is a named JavaScript function; the engine invokes it with the
//! arguments from the filter, once per page, and only when a list asks.

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;

use adblock::resources::{MimeType, Resource, ResourceType};

pub fn resources() -> Vec<Resource> {
    vec![
        resource("json-prune.js", &source(JSON_PRUNE)),
        resource("json-prune-fetch-response.js", &source(JSON_PRUNE_FETCH)),
    ]
}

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
}
