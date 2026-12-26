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
/// Once stopping, how long the requests still running may take: a client
/// that no longer reads (a phone gone to sleep with the page open) does not
/// hold the stop until systemd kills the server.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(10);

pub async fn serve(app: Arc<App>, listen: Option<SocketAddr>) -> Result<()> {
    let idle_exit = app.settings.idle_exit;
    let shutdown = stop_signal(Arc::clone(&app), idle_exit);
    let grace = grace_over(Arc::clone(&app));
    tokio::pin!(grace);
    let routes = router(app);
    let mut fds = ListenFd::from_env();
    if let Some(listener) = fds.take_unix_listener(0).context("socket of systemd")? {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::UnixListener::from_std(listener)?;
        tracing::info!("serving on the socket of systemd");
        bounded(
            axum::serve(listener, routes).with_graceful_shutdown(shutdown),
            &mut grace,
        )
        .await?;
    } else if let Some(listener) = fds.take_tcp_listener(0).context("socket of systemd")? {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        tracing::info!("serving on the TCP socket of systemd");
        bounded(
            axum::serve(listener, routes).with_graceful_shutdown(shutdown),
            &mut grace,
        )
        .await?;
    } else if let Some(address) = listen {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .with_context(|| format!("{address}"))?;
        tracing::info!(%address, "serving");
        bounded(
            axum::serve(listener, routes).with_graceful_shutdown(shutdown),
            &mut grace,
        )
        .await?;
    } else {
        bail!("no socket: start through nabweb.socket, or give --listen");
    }
    Ok(())
}

/// `SHUTDOWN_GRACE` after the stop began (`App::stopping`).
async fn grace_over(app: Arc<App>) {
    let mut stopping = app.stopping.subscribe();
    if stopping.wait_for(|stopped| *stopped).await.is_err() {
        // `App` dropped: no stop to bound.
        std::future::pending::<()>().await;
    }
    tokio::time::sleep(SHUTDOWN_GRACE).await;
}

/// Serving, ended by `grace` if the requests do not drain in time.
async fn bounded(
    serving: impl std::future::IntoFuture<Output = std::io::Result<()>>,
    grace: &mut std::pin::Pin<&mut impl std::future::Future<Output = ()>>,
) -> Result<()> {
    tokio::select! {
        served = serving.into_future() => Ok(served?),
        () = grace.as_mut() => {
            tracing::warn!("requests still running {} s after the stop: stopping anyway", SHUTDOWN_GRACE.as_secs());
            Ok(())
        }
    }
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

    /// A request that never ends (a client that no longer reads) holds the
    /// stop SHUTDOWN_GRACE at most, and nothing before the stop.
    #[tokio::test(start_paused = true)]
    async fn stop_waits_the_grace_at_most() -> Result<()> {
        let test = TestApp::new(|_| {})?;
        let grace = grace_over(Arc::clone(&test.app));
        tokio::pin!(grace);
        let never = || std::future::pending::<std::io::Result<()>>();
        let serving = tokio::time::timeout(Duration::from_secs(3600), bounded(never(), &mut grace));
        assert!(serving.await.is_err(), "ended before the stop");
        test.app.stopping.send_replace(true);
        let began = tokio::time::Instant::now();
        bounded(never(), &mut grace).await?;
        let waited = began.elapsed();
        assert!(waited >= SHUTDOWN_GRACE, "{waited:?}");
        assert!(
            waited < SHUTDOWN_GRACE + Duration::from_secs(1),
            "{waited:?}"
        );
        Ok(())
    }
}
