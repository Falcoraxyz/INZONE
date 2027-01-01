//! One place for the HTTP agent INZONE uses: ureq over the OS's own TLS
//! (Schannel on Windows), with a timeout, optionally through the proxy from
//! the settings. ureq's convenience calls would pick Rustls, so the provider
//! is always set here.

use std::time::Duration;

use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::logic;

fn tls() -> TlsConfig {
    TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        // With native TLS, trust what Windows trusts, not a bundled list.
        .root_certs(RootCerts::PlatformVerifier)
        .build()
}

pub fn agent(timeout: Duration) -> ureq::Agent {
    // An empty proxy is a direct connection.
    agent_with_proxy(timeout, "").expect("no proxy is always valid")
}

/// An agent for pulling down a large file such as an update: the global
/// budget is long, so a slow connection still finishes, while connecting
/// and a stalled response are still bounded.
pub fn download_agent(timeout: Duration) -> ureq::Agent {
    Config::builder()
        .timeout_global(Some(timeout))
        .timeout_connect(Some(Duration::from_secs(15)))
        .tls_config(tls())
        .build()
        .new_agent()
}

/// An agent that goes through the proxy text from the settings (empty is a
/// direct connection). An unreadable proxy comes back as a sentence.
pub fn agent_with_proxy(timeout: Duration, proxy_text: &str) -> Result<ureq::Agent, String> {
    let spec = logic::parse_proxy(proxy_text)?;
    let mut builder = Config::builder()
        .timeout_global(Some(timeout))
        .tls_config(tls());
    if let Some(spec) = spec {
        let url = if spec.socks {
            format!("socks5://{}:{}", spec.host, spec.port)
        } else {
            format!("http://{}:{}", spec.host, spec.port)
        };
        let proxy = ureq::Proxy::new(&url).map_err(|e| e.to_string())?;
        builder = builder.proxy(Some(proxy));
    }
    Ok(builder.build().new_agent())
}

/// Ask an address-echo service where traffic comes out, through the proxy
/// text as typed. Returns "ip · country, city", with Mullvad named when the
/// exit is one of theirs.
pub fn exit_address(proxy_text: &str) -> Result<String, String> {
    let agent = agent_with_proxy(Duration::from_secs(15), proxy_text)?;
    let mut resp = agent
        .get("https://am.i.mullvad.net/json")
        .call()
        .map_err(|e| e.to_string())?;
    let body = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let ip = value.get("ip").and_then(|v| v.as_str()).unwrap_or("?");
    let country = value.get("country").and_then(|v| v.as_str()).unwrap_or("");
    let city = value.get("city").and_then(|v| v.as_str()).unwrap_or("");
    let place = [country, city]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ");
    let mullvad = value
        .get("mullvad_exit_ip")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let mut out = if place.is_empty() {
        ip.to_string()
    } else {
        format!("{ip} · {place}")
    };
    if mullvad {
        out.push_str(" · Mullvad");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "needs the network"]
    fn exit_address_answers_and_a_dead_proxy_fails() {
        let direct = super::exit_address("").expect("a direct connection answers");
        assert!(!direct.is_empty());
        let dead = super::exit_address("socks5://127.0.0.1:1");
        assert!(dead.is_err(), "a proxy that isn't there must fail, not hang");
    }
}
