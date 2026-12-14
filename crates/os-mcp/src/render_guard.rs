//! Rendering of MCP crawls under the target protection (AGENT-020, OUT-275).
//!
//! MCP crawls render in the engine's own rendering session: their fetcher ([`crate::target::ProtectedFetcher`])
//! shares its guard with the browser ([`os_fetch::Fetch::target_guard`]), and the session starts Chromium behind
//! the guard's SOCKS5 gateway with all other launch options unchanged (tabs, restart and memory limits, cookie
//! lock, language). This module only keeps
//!
//! * [`check_browser`] – the check before an MCP crawl with rendering starts (Chromium missing → error before the
//!   crawl, as before), and
//! * [`launch`] – a single guarded browser outside a crawl (same launch path as the engine session,
//!   [`os_engine::render_glue::GuardedBrowser`]).
use crate::permissions::DomainPolicy;
use std::{sync::Arc, time::Duration};

/// Before an MCP crawl with JavaScript rendering: a Chromium must be available (configured path,
/// `OPENSPIDER_CHROMIUM`, provided or system Chromium). Text crawls need none.
///
/// # Errors
/// No usable Chromium; the message names the reason.
pub fn check_browser(cfg: &os_model::CrawlConfig) -> Result<(), String> {
    if cfg.rendering.mode == os_model::RenderingMode::Text {
        return Ok(());
    }
    os_render::provision::resolve(
        cfg.rendering
            .chromium_path
            .as_deref()
            .map(std::path::Path::new),
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// A browser behind the gateway of a guard built from `policy` (domain list as precheck, private targets
/// per `allow_private_targets`), headless, with the Chromium path of `cfg`.
///
/// # Errors
/// Gateway or browser cannot be started.
pub async fn launch(
    cfg: &os_model::CrawlConfig,
    policy: DomainPolicy,
) -> Result<Arc<dyn os_engine::Renderer>, String> {
    let allow_private = policy.allows_private_targets();
    let guard = os_fetch::guard::TargetGuard::new(
        crate::target::guard_rule(policy, allow_private),
        &cfg.network.resolve,
        Duration::from_secs(10),
        Arc::new(os_model::SystemClock),
    )?;
    let opts = os_render::LaunchOpts {
        chromium_path: cfg.rendering.chromium_path.as_ref().map(Into::into),
        headless: true,
        ..Default::default()
    };
    os_engine::render_glue::GuardedBrowser::launch(opts, Arc::new(guard))
        .await
        .map(|browser| Arc::new(browser) as Arc<dyn os_engine::Renderer>)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
async fn gateway(
    policy: DomainPolicy,
    rules: &[String],
) -> std::io::Result<(u16, tokio::task::JoinHandle<()>)> {
    let allow_private = policy.allows_private_targets();
    let guard = os_fetch::guard::TargetGuard::new(
        crate::target::guard_rule(policy, allow_private),
        rules,
        Duration::from_secs(10),
        Arc::new(os_model::SystemClock),
    )
    .map_err(std::io::Error::other)?;
    os_fetch::guard::gateway::start(Arc::new(guard)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
    };
    // spec: AGENT-020 [M2]
    #[tokio::test]
    async fn chromium_gateway_rejects_private_dns_and_ips_and_only_connects_when_enabled() {
        let target = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = target.local_addr().unwrap();
        for allowed in [false, true] {
            let (port, task) = gateway(DomainPolicy::new(&[], allowed), &[]).await.unwrap();
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
                .await
                .unwrap();
            stream.write_all(&[5, 1, 0]).await.unwrap();
            let mut greeting = [0; 2];
            stream.read_exact(&mut greeting).await.unwrap();
            assert_eq!(greeting, [5, 0]);
            let mut request = vec![5, 1, 0, 3, 9];
            request.extend(b"localhost");
            request.extend(address.port().to_be_bytes());
            stream.write_all(&request).await.unwrap();
            let mut response = [0; 10];
            stream.read_exact(&mut response).await.unwrap();
            assert_eq!(response[1], if allowed { 0 } else { 2 });
            if allowed {
                let (mut peer, _) = target.accept().await.unwrap();
                stream.write_all(b"fixture").await.unwrap();
                let mut bytes = [0; 7];
                peer.read_exact(&mut bytes).await.unwrap();
                assert_eq!(&bytes, b"fixture");
            } else {
                assert!(
                    tokio::time::timeout(Duration::from_millis(30), target.accept())
                        .await
                        .is_err()
                );
            }
            task.abort();
        }
    }
}
