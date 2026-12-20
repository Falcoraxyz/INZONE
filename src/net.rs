//! One place for the HTTP agent INZONE uses: ureq over the OS's own TLS
//! (Schannel on Windows), with a timeout. ureq's convenience calls would pick
//! Rustls, so the provider is always set here.

use std::time::Duration;

use ureq::config::Config;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

pub fn agent(timeout: Duration) -> ureq::Agent {
    Config::builder()
        .timeout_global(Some(timeout))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                // With native TLS, trust what Windows trusts, not a bundled list.
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent()
}
