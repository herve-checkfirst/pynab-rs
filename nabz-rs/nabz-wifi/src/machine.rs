//! The state machine, after comitup's (`states.py`), for a single Wi-Fi
//! device: connected → connection lost → known networks tried → access point
//! and portal → credentials received → success (connected) or failure (back
//! to the access point, with the reason on the portal).
//!
//! Each state is an async function that returns the next one. Network and
//! side effects go through the `Network` and `Host` traits, faked in the
//! tests; time is tokio's (paused in the tests). Every call to
//! NetworkManager is bounded in time: a hung NetworkManager is an error,
//! and the checks that run in a loop (connected, access point) survive it.

use std::future::Future;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use tokio::sync::mpsc;
use tokio::time::{Instant, interval, sleep, timeout};

use crate::host::{Host, Phase};
use crate::network::{
    ClientProfile, Failure, HotspotProfile, Known, Network, Outcome, Ssid, VisibleNetwork,
    WifiStatus, candidates, visible,
};
use crate::portal::{Request, Shared};

/// The delays of the state machine.
#[derive(Debug, Clone)]
pub struct Timings {
    /// At start and after a loss, for NetworkManager to connect by itself.
    pub nm_grace: Duration,
    /// After the access point, before scanning.
    pub retry_grace: Duration,
    /// Between two status checks while waiting.
    pub status_poll: Duration,
    /// Between two checks of the connection.
    pub connected_poll: Duration,
    /// Longest activation of a known connection, or of the access point.
    pub attempt: Duration,
    /// Longest activation of a connection given on the portal.
    pub join: Duration,
    /// Between the answer of the portal and the end of the access point:
    /// the page reaches the phone.
    pub join_delay: Duration,
    /// Pause after a failed start of the access point.
    pub hotspot_failed_pause: Duration,
    /// Period of the checks in access point mode.
    pub hotspot_tick: Duration,
    /// Known networks are tried again after this long in access point mode…
    pub hotspot_retry: Duration,
    /// …if nobody used the portal for this long…
    pub portal_idle: Duration,
    /// …and after this long in any case.
    pub hotspot_retry_max: Duration,
}

impl Default for Timings {
    fn default() -> Timings {
        let seconds = Duration::from_secs;
        Timings {
            nm_grace: seconds(30),
            retry_grace: seconds(15),
            status_poll: seconds(2),
            connected_poll: seconds(15),
            attempt: seconds(45),
            join: seconds(60),
            join_delay: seconds(3),
            hotspot_failed_pause: seconds(60),
            hotspot_tick: seconds(10),
            hotspot_retry: seconds(300),
            portal_idle: seconds(120),
            hotspot_retry_max: seconds(900),
        }
    }
}

/// Longest wait for NetworkManager, beyond the waits of the activations.
pub const NET_WAIT: Duration = Duration::from_secs(30);

/// `future`, or an error after `wait`.
async fn bounded<T>(wait: Duration, future: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(wait, future)
        .await
        .map_err(|_| anyhow!("no answer of NetworkManager"))?
}

/// Time to try the known networks again, from the access point: long enough
/// in it, and nobody on the portal lately (a phone there would be cut), or
/// in it for very long.
pub fn should_retry(
    now: Instant,
    entered: Instant,
    last_request: Instant,
    timings: &Timings,
) -> bool {
    let inside = now.duration_since(entered);
    inside >= timings.hotspot_retry_max
        || (inside >= timings.hotspot_retry
            && now.duration_since(last_request) >= timings.portal_idle)
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Connected(Ssid),
    Connecting { grace: Duration },
    Hotspot { failure: Option<(Ssid, Failure)> },
    Join(ClientProfile),
}

/// The state machine, over NetworkManager (`N`) and the rabbit (`H`).
pub struct Machine<'a, N, H> {
    net: &'a N,
    host: &'a H,
    shared: Shared,
    requests: mpsc::Receiver<Request>,
    hotspot: HotspotProfile,
    timings: Timings,
    /// The last rescan asked from the portal (one per `RESCAN_PERIOD`).
    last_rescan: Option<Instant>,
}

/// Shortest time between two rescans asked from the portal.
pub const RESCAN_PERIOD: Duration = Duration::from_secs(30);

impl<'a, N: Network, H: Host> Machine<'a, N, H> {
    /// A machine; `portal` comes from `Shared::new`.
    pub fn new(
        net: &'a N,
        host: &'a H,
        portal: (Shared, mpsc::Receiver<Request>),
        hotspot: HotspotProfile,
        timings: Timings,
    ) -> Machine<'a, N, H> {
        Machine {
            net,
            host,
            shared: portal.0,
            requests: portal.1,
            hotspot,
            timings,
            last_rescan: None,
        }
    }

    /// Runs until an error (systemd restarts the service).
    pub async fn run(&mut self) -> Result<()> {
        let mut step = self.start().await?;
        loop {
            tracing::debug!(?step, "next step");
            step = match step {
                Step::Connected(ssid) => self.connected(ssid).await?,
                Step::Connecting { grace } => self.connecting(grace).await?,
                Step::Hotspot { failure } => self.hotspot(failure).await?,
                Step::Join(profile) => self.join(profile).await?,
            };
        }
    }

    /// Leaves the rabbit reachable when nabz-wifi stops, even in the middle
    /// of a transition: no join in progress, no access point (NetworkManager
    /// may then connect to a known network by itself), no portal nor
    /// dnsmasq, the web service up.
    pub async fn clean_up(&mut self) {
        if timeout(NET_WAIT, self.net.forget_join()).await.is_err() {
            tracing::warn!("join left: no answer of NetworkManager");
        }
        self.leave_hotspot(true).await;
    }

    /// The only way out of access point mode: portal closed, the access
    /// point stopped (unless an activation replaces it), dnsmasq stopped,
    /// the web service up. Harmless when not in access point mode.
    async fn leave_hotspot(&mut self, stop_access_point: bool) {
        self.host.close_portal().await;
        if stop_access_point && let Err(error) = bounded(NET_WAIT, self.net.stop_hotspot()).await {
            tracing::warn!(error = format!("{error:#}"), "access point left");
        }
        self.host.stop_dns().await;
        if let Err(error) = self.host.start_web().await {
            tracing::error!(error = format!("{error:#}"), "web service not started");
        }
    }

    async fn status(&self) -> Result<WifiStatus> {
        bounded(NET_WAIT, self.net.status()).await
    }

    /// The status, an error being "not connected" (logged).
    async fn client(&self) -> Option<Ssid> {
        match self.status().await {
            Ok(WifiStatus::Client(ssid)) => Some(ssid),
            Ok(_) => None,
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "status unknown");
                None
            }
        }
    }

    /// The known connections; one more try after an error.
    async fn known(&self) -> Result<Vec<Known>> {
        match bounded(NET_WAIT, self.net.known()).await {
            Ok(known) => Ok(known),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "known connections unread");
                sleep(self.timings.status_poll).await;
                bounded(NET_WAIT, self.net.known()).await
            }
        }
    }

    async fn start(&mut self) -> Result<Step> {
        // A previous run may have stopped in access point mode.
        self.leave_hotspot(false).await;
        Ok(match self.status().await? {
            WifiStatus::Client(ssid) => Step::Connected(ssid),
            WifiStatus::AccessPoint => {
                bounded(NET_WAIT, self.net.stop_hotspot()).await?;
                Step::Connecting {
                    grace: self.timings.retry_grace,
                }
            }
            WifiStatus::Disconnected => Step::Connecting {
                grace: self.timings.nm_grace,
            },
        })
    }

    async fn connected(&mut self, ssid: Ssid) -> Result<Step> {
        tracing::info!(?ssid, "connected");
        self.host.announce(Phase::Connected);
        loop {
            sleep(self.timings.connected_poll).await;
            match self.status().await {
                Ok(WifiStatus::Client(_)) => {}
                Ok(status) => {
                    tracing::warn!(?status, "connection lost");
                    return Ok(Step::Connecting {
                        grace: self.timings.nm_grace,
                    });
                }
                // NetworkManager restarting, for instance: checked again.
                Err(error) => tracing::warn!(error = format!("{error:#}"), "status unknown"),
            }
        }
    }

    /// Waits up to `grace` for NetworkManager, then tries the known
    /// connections in sight (all of them if the scan failed); the access
    /// point if none works.
    async fn connecting(&mut self, grace: Duration) -> Result<Step> {
        self.host.announce(Phase::Connecting);
        let deadline = Instant::now() + grace;
        loop {
            if let Some(ssid) = self.client().await {
                return Ok(Step::Connected(ssid));
            }
            if Instant::now() >= deadline {
                break;
            }
            sleep(self.timings.status_poll).await;
        }
        let known = self.known().await?;
        let seen = self.refresh_networks().await;
        for candidate in candidates(&known, seen.as_deref()) {
            if let Some(ssid) = self.client().await {
                return Ok(Step::Connected(ssid));
            }
            tracing::info!(id = ?candidate.id, ssid = ?candidate.ssid, "attempt: known network");
            let wait = self.timings.attempt;
            match bounded(wait + NET_WAIT, self.net.activate(&candidate, wait)).await {
                Ok(Outcome::Activated) => return Ok(Step::Connected(candidate.ssid)),
                Ok(Outcome::Failed(failure)) => {
                    tracing::warn!(id = ?candidate.id, ?failure, "known network failed");
                }
                Err(error) => {
                    tracing::warn!(id = ?candidate.id, error = format!("{error:#}"), "attempt");
                }
            }
        }
        Ok(Step::Hotspot { failure: None })
    }

    /// Scans; the networks seen go to the portal. None if the scan failed.
    async fn refresh_networks(&mut self) -> Option<Vec<VisibleNetwork>> {
        let seen = self.scan_networks().await?;
        self.shared.view().networks = seen.clone();
        Some(seen)
    }

    async fn scan_networks(&self) -> Option<Vec<VisibleNetwork>> {
        match bounded(NET_WAIT, self.net.scan()).await {
            Ok(scan) => {
                let seen = visible(scan, &self.hotspot.ssid);
                tracing::info!(count = seen.len(), "networks seen");
                Some(seen)
            }
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "scan failed");
                None
            }
        }
    }

    /// A rescan asked from the portal. In access point mode the device may
    /// refuse it or see nothing: the list of before is kept then.
    async fn rescan(&mut self) {
        let now = Instant::now();
        if self
            .last_rescan
            .is_some_and(|last| now.duration_since(last) < RESCAN_PERIOD)
        {
            tracing::debug!("rescan skipped: too soon");
            return;
        }
        self.last_rescan = Some(now);
        let seen = self.scan_networks().await.filter(|seen| !seen.is_empty());
        let mut view = self.shared.view();
        view.scan_refused = seen.is_none();
        if let Some(seen) = seen {
            view.networks = seen;
        }
    }

    async fn hotspot(&mut self, failure: Option<(Ssid, Failure)>) -> Result<Step> {
        // NetworkManager may have connected during the scan before.
        if let Some(ssid) = self.client().await {
            return Ok(Step::Connected(ssid));
        }
        tracing::info!(ssid = ?self.hotspot.ssid, "access point");
        // Requests of an earlier access point are stale.
        while self.requests.try_recv().is_ok() {}
        {
            let mut view = self.shared.view();
            view.failure = failure;
            view.scan_refused = false;
        }
        let wait = self.timings.attempt;
        let started = bounded(wait + NET_WAIT, self.net.start_hotspot(&self.hotspot, wait)).await;
        if let Err(error) = &started {
            tracing::error!(
                error = format!("{error:#}"),
                "the access point did not start"
            );
        }
        if let Ok(Outcome::Failed(failure)) = &started {
            tracing::error!(?failure, "the access point did not start");
        }
        if !matches!(started, Ok(Outcome::Activated)) {
            self.leave_hotspot(true).await;
            sleep(self.timings.hotspot_failed_pause).await;
            return Ok(Step::Connecting {
                grace: Duration::ZERO,
            });
        }
        if let Err(error) = self.open_portal().await {
            self.leave_hotspot(true).await;
            return Err(error);
        }
        self.host.announce(Phase::Hotspot);
        let entered = Instant::now();
        let mut tick = interval(self.timings.hotspot_tick);
        loop {
            tokio::select! {
                request = self.requests.recv() => match request {
                    Some(Request::Join(profile)) => return Ok(Step::Join(profile)),
                    Some(Request::Rescan(done)) => {
                        self.rescan().await;
                        let _ = done.send(());
                    }
                    None => bail!("the portal is gone"),
                },
                _ = tick.tick() => {
                    if let Some(step) = self.hotspot_check(entered).await? {
                        return Ok(step);
                    }
                }
            }
        }
    }

    /// The periodic check of access point mode: dnsmasq, the device, and the
    /// time to try the known networks again.
    async fn hotspot_check(&mut self, entered: Instant) -> Result<Option<Step>> {
        if !self.host.dns_alive().await {
            tracing::warn!("dnsmasq ended, started again");
            if let Err(error) = self.host.start_dns().await {
                self.leave_hotspot(true).await;
                return Err(error);
            }
        }
        match self.status().await {
            Ok(WifiStatus::AccessPoint) => {}
            Ok(WifiStatus::Client(ssid)) => {
                tracing::info!(?ssid, "connected by NetworkManager");
                self.leave_hotspot(false).await;
                return Ok(Some(Step::Connected(ssid)));
            }
            Ok(status) => {
                tracing::warn!(?status, "access point lost");
                let failure = self.shared.view().failure.clone();
                self.leave_hotspot(true).await;
                return Ok(Some(if self.known().await?.is_empty() {
                    Step::Hotspot { failure }
                } else {
                    Step::Connecting {
                        grace: self.timings.retry_grace,
                    }
                }));
            }
            Err(error) => tracing::warn!(error = format!("{error:#}"), "status unknown"),
        }
        let last_request = self.shared.view().last_request;
        if should_retry(Instant::now(), entered, last_request, &self.timings)
            && !self.known().await?.is_empty()
        {
            tracing::info!("attempt: the known networks again");
            self.leave_hotspot(true).await;
            return Ok(Some(Step::Connecting {
                grace: self.timings.retry_grace,
            }));
        }
        Ok(None)
    }

    async fn open_portal(&mut self) -> Result<()> {
        self.host.start_dns().await?;
        self.host.stop_web().await?;
        self.host.open_portal().await
    }

    /// A network given on the portal. Its activation replaces the access
    /// point (stopping it first would let NetworkManager take the device).
    /// Any failure, an error of NetworkManager included, goes back to the
    /// access point with its reason.
    async fn join(&mut self, profile: ClientProfile) -> Result<Step> {
        sleep(self.timings.join_delay).await;
        self.leave_hotspot(false).await;
        self.host.announce(Phase::Connecting);
        tracing::info!(ssid = ?profile.ssid, hidden = profile.hidden, "attempt: network of the portal");
        let wait = self.timings.join;
        let failure = match bounded(wait + NET_WAIT, self.net.join(&profile, wait)).await {
            Ok(Outcome::Activated) => return Ok(Step::Connected(profile.ssid)),
            Ok(Outcome::Failed(failure)) => failure,
            Err(error) => {
                tracing::error!(error = format!("{error:#}"), "join");
                // Interrupted by the timeout: its connection must go.
                if timeout(NET_WAIT, self.net.forget_join()).await.is_err() {
                    tracing::warn!("join left: no answer of NetworkManager");
                }
                Failure::Internal
            }
        };
        // The name of the network in the info line above only: warnings
        // are sent by `/journal`.
        tracing::warn!(?failure, "network of the portal failed");
        if let Some(ssid) = self.client().await {
            return Ok(Step::Connected(ssid));
        }
        // The device is free: a good time for a fresh list.
        self.refresh_networks().await;
        Ok(Step::Hotspot {
            failure: Some((profile.ssid, failure)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Psk;
    use crate::network::tests::{known, network, ssid};
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard, PoisonError};

    #[derive(Debug, Default, Clone, Copy, PartialEq)]
    enum Ap {
        #[default]
        Off,
        Activating,
        Up,
    }

    #[derive(Default)]
    struct NetState {
        status: Option<WifiStatus>,
        /// `status()` never answers.
        status_hangs: bool,
        scan: Vec<VisibleNetwork>,
        /// As `Nm::scan` when `RequestScan` is refused with nothing listed.
        scan_fails: bool,
        /// NetworkManager connects by itself during the next scan.
        connects_on_scan: Option<Ssid>,
        known: Vec<Known>,
        /// So many failures of `known()` first.
        known_failures: u32,
        /// Outcome per connection id (default: not found).
        activate: HashMap<String, Outcome>,
        join: Option<Outcome>,
        join_error: bool,
        hotspot_fails: bool,
        ap: Ap,
        /// The connection of a join in progress.
        pending: bool,
        calls: Vec<String>,
    }

    #[derive(Default)]
    struct FakeNet(Mutex<NetState>);

    impl FakeNet {
        fn with(f: impl FnOnce(&mut NetState)) -> FakeNet {
            let net = FakeNet::default();
            f(&mut net.state());
            net
        }
        fn state(&self) -> MutexGuard<'_, NetState> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }
        fn calls(&self) -> Vec<String> {
            self.state().calls.clone()
        }
        fn set_status(&self, status: WifiStatus) {
            self.state().status = Some(status);
        }
        fn hotspot_starts(&self) -> usize {
            self.calls()
                .iter()
                .filter(|c| c.starts_with("start_hotspot"))
                .count()
        }
    }

    impl Network for FakeNet {
        async fn status(&self) -> Result<WifiStatus> {
            let hangs = self.state().status_hangs;
            if hangs {
                std::future::pending::<()>().await;
            }
            Ok(self
                .state()
                .status
                .clone()
                .unwrap_or(WifiStatus::Disconnected))
        }
        async fn scan(&self) -> Result<Vec<VisibleNetwork>> {
            let mut state = self.state();
            state.calls.push("scan".to_owned());
            if let Some(ssid) = state.connects_on_scan.take() {
                state.status = Some(WifiStatus::Client(ssid));
            }
            if state.scan_fails {
                bail!("scan refused, nothing listed");
            }
            Ok(state.scan.clone())
        }
        async fn known(&self) -> Result<Vec<Known>> {
            let mut state = self.state();
            if state.known_failures > 0 {
                state.known_failures -= 1;
                bail!("GetSettings failed");
            }
            Ok(state.known.clone())
        }
        async fn activate(&self, known: &Known, wait: Duration) -> Result<Outcome> {
            sleep(Duration::from_secs(5).min(wait)).await;
            let mut state = self.state();
            state.calls.push(format!("activate {}", known.id));
            state.ap = Ap::Off;
            let outcome = state
                .activate
                .get(&known.id)
                .cloned()
                .unwrap_or(Outcome::Failed(Failure::NotFound));
            state.status = Some(if outcome == Outcome::Activated {
                WifiStatus::Client(known.ssid.clone())
            } else {
                WifiStatus::Disconnected
            });
            Ok(outcome)
        }
        async fn join(&self, profile: &ClientProfile, wait: Duration) -> Result<Outcome> {
            {
                let mut state = self.state();
                state.calls.push(format!("join {}", profile.ssid));
                state.ap = Ap::Off;
                state.status = Some(WifiStatus::Disconnected);
                state.pending = true;
            }
            sleep(Duration::from_secs(10).min(wait)).await;
            let mut state = self.state();
            state.pending = false;
            if state.join_error {
                state.status = Some(WifiStatus::Disconnected);
                bail!("AddConnectionUnsaved: no answer");
            }
            let outcome = state.join.clone().unwrap_or(Outcome::Activated);
            if outcome == Outcome::Activated {
                state.status = Some(WifiStatus::Client(profile.ssid.clone()));
                let new = Known {
                    ssid: profile.ssid.clone(),
                    ..known(&profile.ssid.display(), 99, profile.hidden)
                };
                state.known.push(new);
            } else {
                state.status = Some(WifiStatus::Disconnected);
            }
            Ok(outcome)
        }
        async fn forget_join(&self) {
            let mut state = self.state();
            if state.pending {
                state.pending = false;
                state.status = Some(WifiStatus::Disconnected);
                state.calls.push("forget_join".to_owned());
            }
        }
        async fn start_hotspot(
            &self,
            profile: &HotspotProfile,
            _wait: Duration,
        ) -> Result<Outcome> {
            {
                let mut state = self.state();
                state.calls.push(format!("start_hotspot {}", profile.ssid));
                if state.hotspot_fails {
                    return Ok(Outcome::Failed(Failure::Other(1)));
                }
                state.ap = Ap::Activating;
                state.status = Some(WifiStatus::Disconnected);
            }
            sleep(Duration::from_secs(2)).await;
            let mut state = self.state();
            state.ap = Ap::Up;
            state.status = Some(WifiStatus::AccessPoint);
            Ok(Outcome::Activated)
        }
        async fn stop_hotspot(&self) -> Result<()> {
            let mut state = self.state();
            if state.ap != Ap::Off {
                state.calls.push("stop_hotspot".to_owned());
                state.ap = Ap::Off;
                state.status = Some(WifiStatus::Disconnected);
            }
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeHost {
        events: Mutex<Vec<String>>,
        /// dnsmasq runs.
        dns: Mutex<bool>,
    }

    impl FakeHost {
        fn push(&self, event: &str) {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event.to_owned());
        }
        fn events(&self) -> Vec<String> {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
        fn announced(&self) -> Vec<String> {
            self.events()
                .into_iter()
                .filter_map(|e| e.strip_prefix("announce ").map(str::to_owned))
                .collect()
        }
        /// nginx is up, unless the portal holds port 80.
        fn web_is_up(&self) -> bool {
            let events = self.events();
            let last = events
                .iter()
                .rev()
                .find(|e| *e == "stop_web" || *e == "start_web");
            last.is_none_or(|e| e == "start_web")
        }
        fn dns(&self) -> MutexGuard<'_, bool> {
            self.dns.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    impl Host for FakeHost {
        async fn stop_web(&self) -> Result<()> {
            self.push("stop_web");
            Ok(())
        }
        async fn start_web(&self) -> Result<()> {
            self.push("start_web");
            Ok(())
        }
        async fn start_dns(&self) -> Result<()> {
            self.push("start_dns");
            *self.dns() = true;
            Ok(())
        }
        async fn stop_dns(&self) {
            let was_running = std::mem::replace(&mut *self.dns(), false);
            if was_running {
                self.push("stop_dns");
            }
        }
        async fn dns_alive(&self) -> bool {
            *self.dns()
        }
        async fn open_portal(&self) -> Result<()> {
            self.push("open_portal");
            Ok(())
        }
        async fn close_portal(&self) {
            self.push("close_portal");
        }
        fn announce(&self, phase: Phase) {
            self.push(&format!("announce {}", phase.name()));
        }
    }

    fn profile() -> HotspotProfile {
        HotspotProfile {
            ssid: ssid("Nabaztag-664"),
            psk: None,
        }
    }

    fn portal() -> (Shared, mpsc::Receiver<Request>) {
        Shared::new("Nabaztag-664")
    }

    fn client_profile(name: &str, password: Option<&str>) -> ClientProfile {
        ClientProfile {
            ssid: ssid(name),
            psk: password.and_then(|p| Psk::parse(p).ok()),
            hidden: false,
        }
    }

    /// Runs the machine for `duration` (virtual time) beside `scenario`; an
    /// error if the machine ended before.
    async fn run_for(
        net: &FakeNet,
        host: &FakeHost,
        portal: (Shared, mpsc::Receiver<Request>),
        duration: Duration,
        scenario: impl Future<Output = ()>,
    ) -> Result<()> {
        let mut machine = Machine::new(net, host, portal, profile(), Timings::default());
        let (ended, ()) = tokio::join!(timeout(duration, machine.run()), scenario);
        match ended {
            Err(_) => Ok(()),
            Ok(result) => bail!("the machine ended: {result:?}"),
        }
    }

    fn minutes(n: u64) -> Duration {
        Duration::from_secs(60 * n)
    }

    fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[tokio::test(start_paused = true)]
    async fn connected_at_start_then_lost_then_back() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.status = Some(WifiStatus::Client(ssid("Freebox")));
            s.known = vec![known("Freebox", 10, false)];
            s.scan = vec![network("Freebox", 70, true)];
            s.activate.insert("Freebox".to_owned(), Outcome::Activated);
        });
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            net.set_status(WifiStatus::Disconnected);
        };
        run_for(&net, &host, portal(), minutes(3), scenario).await?;
        assert_eq!(host.announced(), ["CONNECTED", "CONNECTING", "CONNECTED"]);
        assert_eq!(net.calls(), ["scan", "activate Freebox"]);
        assert!(host.web_is_up());
        assert!(!host.events().contains(&"stop_web".to_owned()));
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn networkmanager_reconnects_by_itself() -> Result<()> {
        let net = FakeNet::with(|s| s.status = Some(WifiStatus::Client(ssid("Freebox"))));
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            net.set_status(WifiStatus::Disconnected);
            sleep(seconds(20)).await;
            net.set_status(WifiStatus::Client(ssid("Freebox")));
        };
        run_for(&net, &host, portal(), minutes(3), scenario).await?;
        assert_eq!(host.announced(), ["CONNECTED", "CONNECTING", "CONNECTED"]);
        // Nothing tried: the grace period was enough.
        assert!(net.calls().is_empty());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_hung_networkmanager_does_not_stop_the_machine() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.status = Some(WifiStatus::Client(ssid("Freebox")));
            s.known = vec![known("Freebox", 10, false)];
            s.scan = vec![network("Freebox", 70, true)];
            s.activate.insert("Freebox".to_owned(), Outcome::Activated);
        });
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            net.state().status_hangs = true;
            // Several timeouts of the status.
            sleep(minutes(3)).await;
            let mut state = net.state();
            state.status_hangs = false;
            state.status = Some(WifiStatus::Disconnected);
        };
        run_for(&net, &host, portal(), minutes(6), scenario).await?;
        assert_eq!(host.announced(), ["CONNECTED", "CONNECTING", "CONNECTED"]);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn no_known_network_in_sight_gives_the_access_point() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.known = vec![known("Freebox", 10, false)];
            s.scan = vec![
                network("Voisin", 70, true),
                network("Nabaztag-664", 99, false),
            ];
        });
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        run_for(&net, &host, portal, minutes(2), async {}).await?;
        assert_eq!(net.calls(), ["scan", "start_hotspot Nabaztag-664"]);
        let events = host.events();
        let order: Vec<&str> = events
            .iter()
            .map(String::as_str)
            .filter(|e| ["start_dns", "stop_web", "open_portal", "announce HOTSPOT"].contains(e))
            .collect();
        assert_eq!(
            order,
            ["start_dns", "stop_web", "open_portal", "announce HOTSPOT"]
        );
        assert_eq!(host.announced(), ["CONNECTING", "HOTSPOT"]);
        // The portal shows the networks seen, without its own.
        assert_eq!(shared.view().networks, [network("Voisin", 70, true)]);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_scan_at_start_tries_the_known_networks_first() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.known = vec![known("Freebox", 10, false)];
            s.scan_fails = true;
        });
        let host = FakeHost::default();
        run_for(&net, &host, portal(), minutes(2), async {}).await?;
        assert_eq!(
            net.calls(),
            ["scan", "activate Freebox", "start_hotspot Nabaztag-664"]
        );
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreadable_connection_list_is_read_again() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.known = vec![known("Freebox", 10, false)];
            s.scan = vec![network("Freebox", 70, true)];
            s.known_failures = 1;
            s.activate.insert("Freebox".to_owned(), Outcome::Activated);
        });
        let host = FakeHost::default();
        run_for(&net, &host, portal(), minutes(2), async {}).await?;
        assert_eq!(net.calls(), ["scan", "activate Freebox"]);
        assert_eq!(host.announced(), ["CONNECTING", "CONNECTED"]);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_known_network_then_the_access_point() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.known = vec![known("Freebox", 10, false), known("Cache", 5, true)];
            s.scan = vec![network("Freebox", 70, true)];
            s.activate.insert(
                "Freebox".to_owned(),
                Outcome::Failed(Failure::WrongPassword),
            );
        });
        let host = FakeHost::default();
        run_for(&net, &host, portal(), minutes(3), async {}).await?;
        assert_eq!(
            net.calls(),
            [
                "scan",
                "activate Freebox",
                "activate Cache",
                "start_hotspot Nabaztag-664"
            ]
        );
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn credentials_from_the_portal_then_success() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            let profile = client_profile("Freebox", Some("motdepasse"));
            assert!(shared.request(Request::Join(profile)).is_ok());
        };
        run_for(&net, &host, portal, minutes(3), scenario).await?;
        assert_eq!(
            net.calls(),
            ["scan", "start_hotspot Nabaztag-664", "join Freebox"]
        );
        assert_eq!(
            host.announced(),
            ["CONNECTING", "HOTSPOT", "CONNECTING", "CONNECTED"]
        );
        assert!(host.web_is_up());
        // The portal is closed before nginx starts again.
        let events = host.events();
        let close = events.iter().rposition(|e| e == "close_portal");
        let start = events.iter().rposition(|e| e == "start_web");
        assert!(close < start);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn credentials_from_the_portal_then_failure() -> Result<()> {
        let net = FakeNet::with(|s| s.join = Some(Outcome::Failed(Failure::WrongPassword)));
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            let profile = client_profile("Freebox", Some("mauvais!"));
            assert!(shared.request(Request::Join(profile)).is_ok());
        };
        run_for(&net, &host, portal, minutes(3), scenario).await?;
        assert_eq!(
            net.calls(),
            [
                "scan",
                "start_hotspot Nabaztag-664",
                "join Freebox",
                "scan",
                "start_hotspot Nabaztag-664"
            ]
        );
        assert_eq!(
            host.announced(),
            ["CONNECTING", "HOTSPOT", "CONNECTING", "HOTSPOT"]
        );
        assert_eq!(
            shared.view().failure,
            Some((ssid("Freebox"), Failure::WrongPassword))
        );
        // Back in access point mode: nginx stopped, the portal open.
        assert!(!host.web_is_up());
        assert_eq!(
            host.events().last().map(String::as_str),
            Some("announce HOTSPOT")
        );
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_of_networkmanager_during_a_join_goes_back_to_the_portal() -> Result<()> {
        let net = FakeNet::with(|s| s.join_error = true);
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            let profile = client_profile("Freebox", Some("motdepasse"));
            assert!(shared.request(Request::Join(profile)).is_ok());
        };
        run_for(&net, &host, portal, minutes(3), scenario).await?;
        assert_eq!(net.hotspot_starts(), 2);
        assert_eq!(
            shared.view().failure,
            Some((ssid("Freebox"), Failure::Internal))
        );
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn networkmanager_connecting_after_a_failed_join_skips_the_access_point() -> Result<()> {
        let net = FakeNet::with(|s| s.join = Some(Outcome::Failed(Failure::WrongPassword)));
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            net.state().connects_on_scan = Some(ssid("Freebox"));
            let profile = client_profile("Voisin", Some("mauvais!"));
            assert!(shared.request(Request::Join(profile)).is_ok());
        };
        run_for(&net, &host, portal, minutes(3), scenario).await?;
        assert_eq!(
            net.calls(),
            ["scan", "start_hotspot Nabaztag-664", "join Voisin", "scan"]
        );
        assert_eq!(
            host.announced().last().map(String::as_str),
            Some("CONNECTED")
        );
        assert!(host.web_is_up());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn the_known_networks_are_tried_again_from_the_access_point() -> Result<()> {
        let net = FakeNet::with(|s| s.known = vec![known("Freebox", 10, false)]);
        let host = FakeHost::default();
        let scenario = async {
            // The box comes back.
            sleep(minutes(3)).await;
            let mut state = net.state();
            state.scan = vec![network("Freebox", 70, true)];
            state
                .activate
                .insert("Freebox".to_owned(), Outcome::Activated);
        };
        run_for(&net, &host, portal(), minutes(10), scenario).await?;
        assert_eq!(
            net.calls(),
            [
                "scan",
                "start_hotspot Nabaztag-664",
                "stop_hotspot",
                "scan",
                "activate Freebox"
            ]
        );
        assert_eq!(
            host.announced(),
            ["CONNECTING", "HOTSPOT", "CONNECTING", "CONNECTED"]
        );
        assert!(host.web_is_up());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_phone_on_the_portal_delays_the_retry_up_to_15_minutes() -> Result<()> {
        let net = FakeNet::with(|s| s.known = vec![known("Freebox", 10, false)]);
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            for minute in 1..=20 {
                sleep(minutes(1)).await;
                shared.view().last_request = Instant::now();
                if minute == 14 {
                    // The access point is up since about 30 s.
                    assert!(!net.calls().contains(&"stop_hotspot".to_owned()));
                }
            }
        };
        run_for(&net, &host, portal, minutes(20), scenario).await?;
        assert!(net.calls().contains(&"stop_hotspot".to_owned()));
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn without_known_networks_the_access_point_stays() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        run_for(&net, &host, portal(), minutes(30), async {}).await?;
        assert_eq!(net.calls(), ["scan", "start_hotspot Nabaztag-664"]);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn the_access_point_lost_then_networkmanager_connected() -> Result<()> {
        let net = FakeNet::with(|s| s.known = vec![known("Freebox", 10, false)]);
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            {
                let mut state = net.state();
                state.ap = Ap::Off;
                state.status = Some(WifiStatus::Client(ssid("Freebox")));
            }
            sleep(seconds(10)).await;
            assert_eq!(
                host.announced().last().map(String::as_str),
                Some("CONNECTED")
            );
            assert!(host.web_is_up());
            assert!(!*host.dns());
        };
        run_for(&net, &host, portal(), minutes(2), scenario).await?;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn the_access_point_lost_without_known_networks_is_started_again() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            let mut state = net.state();
            state.ap = Ap::Off;
            state.status = Some(WifiStatus::Disconnected);
        };
        run_for(&net, &host, portal(), minutes(2), scenario).await?;
        assert_eq!(net.hotspot_starts(), 2);
        assert_eq!(net.state().status, Some(WifiStatus::AccessPoint));
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_leftover_access_point_at_start_is_stopped() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.status = Some(WifiStatus::AccessPoint);
            s.ap = Ap::Up;
        });
        let host = FakeHost::default();
        run_for(&net, &host, portal(), seconds(5), async {}).await?;
        assert_eq!(net.calls(), ["stop_hotspot"]);
        // nginx is started first: the previous run may have stopped it.
        assert_eq!(host.events()[..2], ["close_portal", "start_web"]);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_rescan_refused_in_access_point_mode_keeps_the_list() -> Result<()> {
        let net = FakeNet::with(|s| s.scan = vec![network("Voisin", 70, true)]);
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let rescan = async || {
            sleep(RESCAN_PERIOD).await;
            let (done, wait) = tokio::sync::oneshot::channel();
            assert!(shared.request(Request::Rescan(done)).is_ok());
            assert!(wait.await.is_ok());
            let view = shared.view();
            (view.scan_refused, view.networks.clone())
        };
        let scenario = async {
            sleep(minutes(1)).await;
            net.state().scan_fails = true;
            assert_eq!(rescan().await, (true, vec![network("Voisin", 70, true)]));
            // An empty list in access point mode: the old one is kept too.
            {
                let mut state = net.state();
                state.scan_fails = false;
                state.scan = vec![];
            }
            assert_eq!(rescan().await, (true, vec![network("Voisin", 70, true)]));
            net.state().scan = vec![network("Nouveau", 50, false)];
            assert_eq!(rescan().await, (false, vec![network("Nouveau", 50, false)]));
        };
        run_for(&net, &host, portal, minutes(4), scenario).await?;
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn rescans_are_one_per_30_seconds() -> Result<()> {
        let net = FakeNet::with(|s| s.scan = vec![network("Voisin", 70, true)]);
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            for _ in 0..5 {
                let (done, wait) = tokio::sync::oneshot::channel();
                assert!(shared.request(Request::Rescan(done)).is_ok());
                assert!(wait.await.is_ok());
            }
        };
        run_for(&net, &host, portal, minutes(2), scenario).await?;
        // The scan before the access point, and one rescan.
        assert_eq!(net.calls().iter().filter(|c| *c == "scan").count(), 2);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_access_point_restores_nginx_and_tries_again() -> Result<()> {
        let net = FakeNet::with(|s| s.hotspot_fails = true);
        let host = FakeHost::default();
        run_for(&net, &host, portal(), minutes(3), async {}).await?;
        assert!(host.web_is_up());
        assert!(!host.events().contains(&"open_portal".to_owned()));
        assert!(net.hotspot_starts() >= 2);
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn clean_up_leaves_the_rabbit_reachable() -> Result<()> {
        let net = FakeNet::with(|s| {
            s.status = Some(WifiStatus::AccessPoint);
            s.ap = Ap::Up;
        });
        let host = FakeHost::default();
        host.start_dns().await?;
        let mut machine = Machine::new(&net, &host, portal(), profile(), Timings::default());
        machine.clean_up().await;
        assert_eq!(net.calls(), ["stop_hotspot"]);
        assert!(!*host.dns());
        assert!(host.web_is_up());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_during_the_start_of_the_access_point() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let mut machine = Machine::new(&net, &host, portal(), profile(), Timings::default());
        // Start grace (30 s), scan, then the access point activates for 2 s.
        assert!(timeout(seconds(31), machine.run()).await.is_err());
        assert_eq!(net.state().ap, Ap::Activating);
        machine.clean_up().await;
        assert_eq!(net.state().ap, Ap::Off);
        assert!(host.web_is_up());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_during_a_join() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let mut machine = Machine::new(&net, &host, portal, profile(), Timings::default());
        let profile = client_profile("Freebox", Some("motdepasse"));
        let run = async {
            let _ = timeout(seconds(50), machine.run()).await;
        };
        let scenario = async {
            sleep(seconds(40)).await;
            assert!(shared.request(Request::Join(profile)).is_ok());
        };
        tokio::join!(run, scenario);
        // Join asked at 40 s, started at 43 s, 10 s long: cut in the middle.
        assert!(net.state().pending);
        machine.clean_up().await;
        assert!(!net.state().pending);
        assert!(net.calls().contains(&"forget_join".to_owned()));
        assert_eq!(net.state().ap, Ap::Off);
        assert!(host.web_is_up());
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn dnsmasq_runs_with_the_access_point_only() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let portal = portal();
        let shared = portal.0.clone();
        let scenario = async {
            sleep(minutes(1)).await;
            assert!(*host.dns());
            assert!(
                shared
                    .request(Request::Join(client_profile("Freebox", None)))
                    .is_ok()
            );
        };
        run_for(&net, &host, portal, minutes(3), scenario).await?;
        assert!(!*host.dns());
        let events = host.events();
        let position = |name: &str| events.iter().position(|e| e == name);
        // Started after the access point is up, before nginx stops; stopped
        // before the activation of the network of the portal.
        assert!(position("start_dns") < position("stop_web"));
        assert!(position("stop_dns") < position("announce CONNECTED"));
        Ok(())
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_dnsmasq_is_started_again() -> Result<()> {
        let net = FakeNet::default();
        let host = FakeHost::default();
        let scenario = async {
            sleep(minutes(1)).await;
            *host.dns() = false;
            sleep(seconds(15)).await;
            assert!(*host.dns());
        };
        run_for(&net, &host, portal(), minutes(2), scenario).await?;
        let starts = host.events().iter().filter(|e| *e == "start_dns").count();
        assert_eq!(starts, 2);
        Ok(())
    }

    #[test]
    fn retry_rule() {
        let timings = Timings::default();
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        assert!(!should_retry(at(299), t0, t0, &timings));
        assert!(should_retry(at(300), t0, t0, &timings));
        assert!(!should_retry(at(300), t0, at(200), &timings));
        assert!(should_retry(at(320), t0, at(200), &timings));
        // The portal in use: 15 minutes at most.
        assert!(!should_retry(at(899), t0, at(899), &timings));
        assert!(should_retry(at(900), t0, at(900), &timings));
    }
}
