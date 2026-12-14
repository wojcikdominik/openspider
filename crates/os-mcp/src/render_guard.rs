//! Chromium connects only through a local SOCKS5 gateway. DNS is resolved and checked once,
//! then the gateway connects to that exact IP. The gateway never implements UDP or BIND.
//! The gateway itself is the shared one in `os_fetch::guard::gateway` (OUT-275); MCP hooks in its
//! domain list and the `allow_private_targets` mode.
use crate::permissions::DomainPolicy;
use std::{sync::Arc, time::Duration};

pub struct GuardedRenderer {
    renderer: os_render::Renderer,
    gateway: tokio::task::JoinHandle<()>,
}
impl Drop for GuardedRenderer {
    fn drop(&mut self) {
        self.gateway.abort();
    }
}
impl os_engine::Renderer for GuardedRenderer {
    fn render<'a>(
        &'a self,
        url: &'a str,
        opts: &'a os_render::RenderOpts,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<os_render::RenderedPage, os_render::RenderError>,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(self.renderer.render(url, opts))
    }
}
pub async fn launch(
    cfg: &os_model::CrawlConfig,
    policy: DomainPolicy,
) -> Result<Arc<dyn os_engine::Renderer>, String> {
    let (port, gateway) = gateway(policy, &cfg.network.resolve)
        .await
        .map_err(|e| e.to_string())?;
    launch_through(cfg, port, gateway).await
}

/// Wie [`launch`] mit einem vorhandenen Schutz (OUT-275): CLI-Crawls mit `--private-targets block` teilen
/// sich den Schutz des geschützten Abrufs (Positivliste, Host-Auflösungen, Wiederverwendung geprüfter
/// Antworten); der Browser verbindet nur über das Gateway dieses Schutzes.
///
/// # Errors
/// Gateway oder Browser nicht startbar.
pub async fn launch_with_guard(
    cfg: &os_model::CrawlConfig,
    guard: Arc<os_fetch::guard::TargetGuard>,
) -> Result<Arc<dyn os_engine::Renderer>, String> {
    let (port, gateway) = os_fetch::guard::gateway::start(guard)
        .await
        .map_err(|e| e.to_string())?;
    launch_through(cfg, port, gateway).await
}

async fn launch_through(
    cfg: &os_model::CrawlConfig,
    port: u16,
    gateway: tokio::task::JoinHandle<()>,
) -> Result<Arc<dyn os_engine::Renderer>, String> {
    let mut opts = os_render::LaunchOpts {
        chromium_path: cfg.rendering.chromium_path.as_ref().map(Into::into),
        headless: true,
        protected_network: true,
        ..Default::default()
    };
    opts.network.proxy = os_model::settings::ProxySettings {
        mode: os_model::ProxyMode::Manual,
        kind: os_model::ProxyKind::Socks5,
        host: "127.0.0.1".into(),
        port,
        username: None,
        bypass: vec![],
    };
    // Chromium must not resolve targets itself (SOCKS carries the original host).
    opts.host_resolver_rules = vec!["MAP * ~NOTFOUND , EXCLUDE 127.0.0.1".into()];
    match os_render::Renderer::launch(opts).await {
        Ok(renderer) => Ok(Arc::new(GuardedRenderer { renderer, gateway })),
        Err(e) => {
            gateway.abort();
            Err(e.to_string())
        }
    }
}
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
