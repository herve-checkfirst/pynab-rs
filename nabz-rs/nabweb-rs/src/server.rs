//! Serving: on the socket passed by systemd (`nabweb.socket`, `LISTEN_FDS`),
//! or on a TCP address in development; stops on SIGTERM, or once idle long
//! enough (systemd keeps the socket and starts nabweb-rs on the next
//! request).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use listenfd::ListenFd;
use tokio::signal::unix::{SignalKind, signal};

use crate::app::{App, router};

/// How often idleness is checked, at most.
const IDLE_CHECK: Duration = Duration::from_secs(30);

pub async fn serve(app: Arc<App>, listen: Option<SocketAddr>) -> Result<()> {
    let idle_exit = app.settings.idle_exit;
    let shutdown = stop_signal(Arc::clone(&app), idle_exit);
    let routes = router(app);
    let mut fds = ListenFd::from_env();
    if let Some(listener) = fds.take_unix_listener(0).context("socket of systemd")? {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::UnixListener::from_std(listener)?;
        tracing::info!("serving on the socket of systemd");
        axum::serve(listener, routes)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else if let Some(listener) = fds.take_tcp_listener(0).context("socket of systemd")? {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        tracing::info!("serving on the TCP socket of systemd");
        axum::serve(listener, routes)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else if let Some(address) = listen {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("{address}"))?;
        tracing::info!(%address, "serving");
        axum::serve(listener, routes)
            .with_graceful_shutdown(shutdown)
            .await?;
    } else {
        bail!("no socket: start through nabweb.socket, or give --listen");
    }
    Ok(())
}

/// Resolves on SIGTERM, SIGINT, or after `idle_exit` without requests.
async fn stop_signal(app: Arc<App>, idle_exit: Option<Duration>) {
    let idle = async {
        let Some(limit) = idle_exit else {
            return std::future::pending().await;
        };
        loop {
            tokio::time::sleep(limit.min(IDLE_CHECK)).await;
            if app.activity.idle_for().is_some_and(|idle| idle >= limit) {
                tracing::info!("no request for {} s: stopping", limit.as_secs());
                return;
            }
        }
    };
    let terminate = async {
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                terminate.recv().await;
            }
            Err(error) => {
                tracing::warn!(%error, "SIGTERM not handled");
                std::future::pending::<()>().await;
            }
        }
    };
    tokio::select! {
        () = idle => {}
        () = terminate => tracing::info!("SIGTERM: stopping"),
        _ = tokio::signal::ctrl_c() => tracing::info!("SIGINT: stopping"),
    }
    app.stopping.send_replace(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::TestApp;

    #[tokio::test]
    async fn stops_when_idle() -> Result<()> {
        let test = TestApp::new(|_| {})?;
        let idle = Some(Duration::from_millis(50));
        let stopped = tokio::time::timeout(
            Duration::from_secs(5),
            stop_signal(Arc::clone(&test.app), idle),
        )
        .await;
        assert!(stopped.is_ok());

        // A request in progress keeps it running.
        let _request = test.app.activity.begin();
        let running = tokio::time::timeout(
            Duration::from_millis(300),
            stop_signal(Arc::clone(&test.app), idle),
        )
        .await;
        assert!(running.is_err());
        Ok(())
    }
}
