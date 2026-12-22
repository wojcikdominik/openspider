//! SOCKS5-Gateway für den Browser beim Rendering (AGENT-020, OUT-275).
//!
//! Chromium verbindet nur über dieses Gateway auf Loopback und löst Ziele nicht selbst auf (der SOCKS-Request
//! trägt den Hostnamen). Das Gateway prüft je Verbindung wie der geschützte Abruf ([`TargetGuard`]) und
//! verbindet dann mit genau den geprüften Adressen. UDP und BIND gibt es nicht.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::TargetGuard;

/// Höchstzahl gleichzeitiger Verbindungen über das Gateway.
const MAX_CONNECTIONS: usize = 64;
/// Zeitgrenze für Handshake, Prüfung und Verbindungsaufbau.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Höchste Lebensdauer einer weitergeleiteten Verbindung.
const MAX_LIFETIME: Duration = Duration::from_secs(3600);

/// Startet das Gateway auf `127.0.0.1` mit einem freien Port. Liefert den Port und die Aufgabe; wer die
/// Aufgabe abbricht, beendet das Gateway.
///
/// # Errors
/// Der Port lässt sich nicht öffnen.
pub async fn start(guard: Arc<TargetGuard>) -> std::io::Result<(u16, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let task = tokio::spawn(async move {
        let mut connections = tokio::task::JoinSet::new();
        let limit = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
        loop {
            tokio::select! {
                accepted = listener.accept() => {
                    let Ok((stream, _)) = accepted else { break };
                    let Ok(permit) = limit.clone().try_acquire_owned() else { continue };
                    let guard = guard.clone();
                    connections.spawn(async move {
                        let _permit = permit;
                        let _ = tokio::time::timeout(MAX_LIFETIME, connection(stream, guard)).await;
                    });
                }
                _ = connections.join_next(), if !connections.is_empty() => {}
            }
        }
    });
    Ok((port, task))
}

fn denied() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Blocked target")
}

async fn connection(mut stream: TcpStream, guard: Arc<TargetGuard>) -> std::io::Result<()> {
    let connected = tokio::time::timeout(HANDSHAKE_TIMEOUT, async {
        if stream.read_u8().await? != 5 {
            return Err(denied());
        }
        let count = stream.read_u8().await?;
        let mut methods = vec![0; count as usize];
        stream.read_exact(&mut methods).await?;
        if !methods.contains(&0) {
            return Err(denied());
        }
        stream.write_all(&[5, 0]).await?;
        let mut header = [0; 4];
        stream.read_exact(&mut header).await?;
        if header[..3] != [5, 1, 0] {
            return Err(denied());
        }
        let host = match header[3] {
            1 => {
                let mut bytes = [0; 4];
                stream.read_exact(&mut bytes).await?;
                Ipv4Addr::from(bytes).to_string()
            }
            4 => {
                let mut bytes = [0; 16];
                stream.read_exact(&mut bytes).await?;
                format!("[{}]", Ipv6Addr::from(bytes))
            }
            3 => {
                let len = stream.read_u8().await?;
                let mut bytes = vec![0; len as usize];
                stream.read_exact(&mut bytes).await?;
                String::from_utf8(bytes).map_err(|_| denied())?
            }
            _ => return Err(denied()),
        };
        let port = stream.read_u16().await?;
        if host.is_empty() || host.contains(['/', '@', '#', '?', '\\']) {
            return Err(denied());
        }
        guard
            .precheck(&format!("http://{host}:{port}/"))
            .map_err(|_| denied())?;
        let addresses: Vec<SocketAddr> = guard
            .approve(&host, port, true)
            .await
            .map_err(|_| denied())?;
        guard.note_connection_attempt();
        // SocketAddr, nie der Hostname: eine zweite Namensauflösung kann diese Verbindung nicht umlenken.
        TcpStream::connect(addresses.as_slice()).await
    })
    .await
    .map_err(|_| denied())?;
    match connected {
        Ok(mut remote) => {
            stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
            tokio::io::copy_bidirectional(&mut stream, &mut remote).await?;
        }
        Err(e) => {
            let _ = stream.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await;
            return Err(e);
        }
    }
    Ok(())
}
