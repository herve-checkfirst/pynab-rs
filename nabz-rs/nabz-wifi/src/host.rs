//! What nabz-wifi does on the rabbit besides NetworkManager, behind a trait
//! (`Host`): the web service (nginx) and the portal on port 80, the
//! dnsmasq of the access point (DHCP, and DNS for the captive portal), and the announcements of each phase (nose,
//! nabz, nabblockly, optional external script), which replace
//! `comitup-callback.sh`.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::net::TcpListener;
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

use crate::nabd;
use crate::nm::HOTSPOT_ADDRESS;
use crate::portal::{self, Shared};

/// The phases announced, with the arguments of the external script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Hotspot,
    Connecting,
    Connected,
}

impl Phase {
    /// The argument of the external script, as with comitup.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Hotspot => "HOTSPOT",
            Phase::Connecting => "CONNECTING",
            Phase::Connected => "CONNECTED",
        }
    }
}

/// The side effects of the state machine.
pub trait Host {
    /// Stops the web service, to free port 80.
    async fn stop_web(&self) -> Result<()>;
    async fn start_web(&self) -> Result<()>;
    /// Starts dnsmasq on the access point (DHCP, every name to the rabbit).
    async fn start_dns(&self) -> Result<()>;
    /// Stops it, if it runs.
    async fn stop_dns(&self);
    /// dnsmasq still runs.
    async fn dns_alive(&self) -> bool;
    async fn open_portal(&self) -> Result<()>;
    async fn close_portal(&self);
    /// Queues the announcement of a phase (never waits).
    fn announce(&self, phase: Phase);
}

/// The web service of the rabbit, which holds port 80 out of access point
/// mode (also in `ExecStopPost` of nabz-wifi.service).
pub const WEB_SERVICE: &str = "nginx.service";

/// Files of dnsmasq, in `/run` (gone at the next start of the rabbit).
pub const DNS_DIR: &str = "/run/nabz-wifi";
/// dnsmasq, from the package dnsmasq-base (as NetworkManager uses it).
pub const DNSMASQ: &str = "/usr/sbin/dnsmasq";

/// The configuration of dnsmasq on the access point: DHCP for the phones,
/// and every name resolved to the rabbit (captive portal), the address of the
/// portal given by DHCP (options 160, RFC 7710, and 114, RFC 8910). From
/// comitup (`/usr/share/comitup/dns/dns-hotspot.conf`, GPL-2.0-or-later),
/// with its files in `dir`, and the loopback left alone.
pub fn dns_config(address: &str, interface: &str, dir: &str) -> String {
    let prefix = address
        .rsplit_once('.')
        .map_or(address, |(prefix, _)| prefix);
    format!(
        "# dnsmasq of the access point of nabz-wifi (from comitup, dns-hotspot.conf, GPL-2.0-or-later).\n\
         interface={interface}\n\
         except-interface=lo\n\
         bind-interfaces\n\
         no-resolv\n\
         no-hosts\n\
         address=/#/{address}\n\
         bogus-priv\n\
         domain-needed\n\
         dhcp-range={prefix}.100,{prefix}.150,10m\n\
         dhcp-option=6,{address}\n\
         dhcp-option=160,http://{address}/\n\
         dhcp-option=114,http://{address}/\n\
         dhcp-leasefile={dir}/dnsmasq.leases\n\
         pid-file={dir}/dnsmasq.pid\n"
    )
}

/// How many times dnsmasq is started before giving up (comitup: 5).
const DNS_TRIES: u32 = 5;
/// dnsmasq still running after this long has started.
const DNS_SETTLE: Duration = Duration::from_millis(500);

/// The nose of a phase, a choreography of nabd as in `comitup-callback.sh`.
pub fn nose(phase: Phase) -> &'static str {
    match phase {
        Phase::Hotspot => "nabd/rouge.chor",
        Phase::Connecting => "nabd/orange.chor",
        Phase::Connected => "nabd/vert.chor",
    }
}

/// What `comitup-callback.sh` did for each phase, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// SIGUSR1 to nabz if it runs: it reads its settings again (weather…).
    ReloadNabz,
    StartIfEnabled(&'static str),
    StopIfEnabled(&'static str),
    Nose(Phase),
}

/// The actions of a phase, in the order of the script.
pub fn actions(phase: Phase) -> Vec<Action> {
    match phase {
        Phase::Connected => vec![
            Action::ReloadNabz,
            Action::StartIfEnabled("nabblockly.service"),
            Action::Nose(phase),
        ],
        Phase::Hotspot => vec![
            Action::StopIfEnabled("nabblockly.service"),
            Action::Nose(phase),
        ],
        Phase::Connecting => vec![Action::Nose(phase)],
    }
}

const SYSTEMCTL_WAIT: Duration = Duration::from_secs(60);
const SCRIPT_WAIT: Duration = Duration::from_secs(30);

/// The rabbit.
pub struct System {
    interface: String,
    dns_dir: PathBuf,
    dnsmasq: Mutex<Option<Child>>,
    shared: Shared,
    /// The portal server, and how to stop it.
    server: Mutex<Option<(JoinHandle<()>, oneshot::Sender<()>)>>,
    announcements: mpsc::Sender<Phase>,
}

impl System {
    /// Also starts the task that runs the announcements, one after the
    /// other.
    pub fn new(external_callback: Option<PathBuf>, interface: &str, shared: Shared) -> System {
        let (announcements, queue) = mpsc::channel(16);
        tokio::spawn(announce_all(queue, external_callback));
        System {
            interface: interface.to_owned(),
            dns_dir: PathBuf::from(DNS_DIR),
            dnsmasq: Mutex::new(None),
            shared,
            server: Mutex::new(None),
            announcements,
        }
    }
}

impl Host for System {
    async fn stop_web(&self) -> Result<()> {
        tracing::info!(service = WEB_SERVICE, "web service stopped");
        systemctl(&["stop", WEB_SERVICE]).await
    }

    async fn start_web(&self) -> Result<()> {
        systemctl(&["start", WEB_SERVICE]).await
    }

    async fn start_dns(&self) -> Result<()> {
        let mut dnsmasq = self.dnsmasq.lock().await;
        if let Some(mut old) = dnsmasq.take() {
            stop_child(&mut old).await;
        }
        // The directory comes from systemd (RuntimeDirectory=nabz-wifi).
        let conf = self.dns_dir.join("dnsmasq.conf");
        let dir = self.dns_dir.to_string_lossy();
        std::fs::write(&conf, dns_config(HOTSPOT_ADDRESS, &self.interface, &dir))
            .with_context(|| format!("writing {}", conf.display()))?;
        // As comitup: a few tries, the address of the access point may come
        // up a little late.
        for attempt in 1..=DNS_TRIES {
            let mut child = Command::new(DNSMASQ)
                .arg("--keep-in-foreground")
                .arg(format!("--conf-file={}", conf.display()))
                .stdin(std::process::Stdio::null())
                .kill_on_drop(true)
                .spawn()
                .with_context(|| format!("running {DNSMASQ}"))?;
            sleep(DNS_SETTLE).await;
            match child.try_wait() {
                Ok(None) => {
                    tracing::info!(pid = child.id(), "dnsmasq started");
                    *dnsmasq = Some(child);
                    return Ok(());
                }
                Ok(Some(status)) => tracing::warn!(attempt, "dnsmasq ended: {status}"),
                Err(error) => tracing::warn!(attempt, %error, "dnsmasq"),
            }
            sleep(Duration::from_millis(100)).await;
        }
        bail!("dnsmasq does not start")
    }

    async fn stop_dns(&self) {
        if let Some(mut child) = self.dnsmasq.lock().await.take() {
            stop_child(&mut child).await;
            tracing::info!("dnsmasq stopped");
        }
    }

    async fn dns_alive(&self) -> bool {
        match self.dnsmasq.lock().await.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    async fn open_portal(&self) -> Result<()> {
        let mut server = self.server.lock().await;
        if server.is_some() {
            return Ok(());
        }
        // nginx may take a moment to release the port.
        let mut tries = 0;
        let listener = loop {
            // The access point only, not every interface.
            match TcpListener::bind((HOTSPOT_ADDRESS, 80)).await {
                Ok(listener) => break listener,
                Err(error) if tries < 10 => {
                    tracing::debug!(%error, "port 80 busy");
                    tries += 1;
                    sleep(Duration::from_millis(500)).await;
                }
                Err(error) => return Err(error).context("binding the portal on port 80"),
            }
        };
        let app = portal::router(self.shared.clone());
        let (stop, stopped) = oneshot::channel();
        *server = Some((tokio::spawn(portal::serve(listener, app, stopped)), stop));
        tracing::info!("portal open on port 80");
        Ok(())
    }

    /// The requests in progress get `portal::SHUTDOWN_WAIT` to end, then
    /// the server is aborted; port 80 is free once its task is gone.
    async fn close_portal(&self) {
        if let Some((mut server, stop)) = self.server.lock().await.take() {
            let _ = stop.send(());
            if timeout(portal::SHUTDOWN_WAIT + Duration::from_secs(1), &mut server)
                .await
                .is_err()
            {
                server.abort();
                let _ = server.await;
            }
            tracing::info!("portal closed");
        }
    }

    fn announce(&self, phase: Phase) {
        if let Err(error) = self.announcements.try_send(phase) {
            tracing::warn!(phase = phase.name(), %error, "announcement dropped");
        }
    }
}

async fn announce_all(mut queue: mpsc::Receiver<Phase>, script: Option<PathBuf>) {
    while let Some(phase) = queue.recv().await {
        tracing::info!(phase = phase.name(), "announcing");
        for action in actions(phase) {
            if let Err(error) = run_action(action).await {
                tracing::warn!(?action, error = format!("{error:#}"), "announcement");
            }
        }
        if let Some(script) = &script
            && let Err(error) = run_script(script, phase).await
        {
            tracing::warn!(script = %script.display(), error = format!("{error:#}"), "callback");
        }
    }
}

async fn run_action(action: Action) -> Result<()> {
    match action {
        Action::ReloadNabz => {
            if succeeds(&["is-active", "--quiet", "nabz.service"]).await {
                systemctl(&[
                    "kill",
                    "--signal=SIGUSR1",
                    "--kill-who=main",
                    "nabz.service",
                ])
                .await?;
            }
        }
        Action::StartIfEnabled(unit) => {
            if succeeds(&["is-enabled", "--quiet", unit]).await {
                systemctl(&["start", "--no-block", unit]).await?;
            }
        }
        Action::StopIfEnabled(unit) => {
            if succeeds(&["is-enabled", "--quiet", unit]).await {
                systemctl(&["stop", "--no-block", unit]).await?;
            }
        }
        Action::Nose(phase) => nabd::play(nabd::ADDRESS, nose(phase)).await?,
    }
    Ok(())
}

/// A script nobody but its owner can change: neither it nor its directory
/// is writable by the group or by everyone (it runs as its owner, root
/// often).
pub fn script_is_safe(file_mode: u32, directory_mode: u32) -> bool {
    file_mode & 0o022 == 0 && directory_mode & 0o022 == 0
}

/// The external script, as comitup runs it: under the owner of the file,
/// output discarded. Refused when others can change it.
async fn run_script(script: &Path, phase: Phase) -> Result<()> {
    let metadata = match std::fs::metadata(script) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).context("reading the script"),
    };
    if metadata.mode() & 0o111 == 0 {
        bail!("not executable");
    }
    let directory = script.parent().unwrap_or(Path::new("/"));
    let directory_mode = std::fs::metadata(directory)
        .context("reading the directory of the script")?
        .mode();
    if !script_is_safe(metadata.mode(), directory_mode) {
        bail!("refused: the script or its directory is writable by others");
    }
    // Without supplementary groups (the standard library drops them when
    // root changes its user).
    let status = Command::new(script)
        .arg(phase.name())
        .uid(metadata.uid())
        .gid(metadata.gid())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status();
    let status = timeout(SCRIPT_WAIT, status)
        .await
        .context("too long")?
        .context("cannot run it")?;
    if !status.success() {
        bail!("ended with {status}");
    }
    Ok(())
}

/// SIGKILL and reap (dnsmasq has nothing to save: its leases are in /run).
async fn stop_child(child: &mut Child) {
    if let Err(error) = child.kill().await {
        tracing::warn!(%error, "cannot stop dnsmasq");
    }
}

async fn systemctl(args: &[&str]) -> Result<()> {
    let status = Command::new("systemctl")
        .args(args)
        .kill_on_drop(true)
        .status();
    let status = timeout(SYSTEMCTL_WAIT, status)
        .await
        .with_context(|| format!("systemctl {} too long", args.join(" ")))?
        .with_context(|| format!("running systemctl {}", args.join(" ")))?;
    if !status.success() {
        bail!("systemctl {}: {status}", args.join(" "));
    }
    Ok(())
}

async fn succeeds(args: &[&str]) -> bool {
    systemctl(args).await.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dnsmasq_configuration_of_the_portal() {
        let text = dns_config("10.41.0.1", "wlan0", "/run/nabz-wifi");
        for line in [
            "interface=wlan0",
            "except-interface=lo",
            "address=/#/10.41.0.1",
            "dhcp-range=10.41.0.100,10.41.0.150,10m",
            "dhcp-option=6,10.41.0.1",
            "dhcp-option=160,http://10.41.0.1/",
            "dhcp-option=114,http://10.41.0.1/",
            "dhcp-leasefile=/run/nabz-wifi/dnsmasq.leases",
            "pid-file=/run/nabz-wifi/dnsmasq.pid",
        ] {
            assert!(text.lines().any(|l| l == line), "{line}");
        }
        // Nothing outside of /run/nabz-wifi.
        assert!(!text.contains("/var/"));
        assert!(
            text.lines()
                .all(|line| line.starts_with('#') || !line.contains(' '))
        );
    }

    #[test]
    fn the_noses_of_comitup_callback() {
        assert_eq!(nose(Phase::Hotspot), "nabd/rouge.chor");
        assert_eq!(nose(Phase::Connecting), "nabd/orange.chor");
        assert_eq!(nose(Phase::Connected), "nabd/vert.chor");
    }

    #[test]
    fn scripts_writable_by_others_are_refused() {
        assert!(script_is_safe(0o100755, 0o40755));
        assert!(script_is_safe(0o100700, 0o40700));
        assert!(!script_is_safe(0o100775, 0o40755));
        assert!(!script_is_safe(0o100757, 0o40755));
        assert!(!script_is_safe(0o100755, 0o40775));
        assert!(!script_is_safe(0o100755, 0o41777));
    }

    #[test]
    fn the_actions_of_each_phase() {
        assert_eq!(
            actions(Phase::Connected),
            [
                Action::ReloadNabz,
                Action::StartIfEnabled("nabblockly.service"),
                Action::Nose(Phase::Connected)
            ]
        );
        assert_eq!(
            actions(Phase::Hotspot),
            [
                Action::StopIfEnabled("nabblockly.service"),
                Action::Nose(Phase::Hotspot)
            ]
        );
        assert_eq!(
            actions(Phase::Connecting),
            [Action::Nose(Phase::Connecting)]
        );
        assert_eq!(Phase::Connecting.name(), "CONNECTING");
    }
}
