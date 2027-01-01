//! NetworkManager over D-Bus (zbus), restricted to the API of
//! NetworkManager 1.30 (Raspbian 11): `ActivateConnection`,
//! `DeactivateConnection`, `AddConnectionUnsaved`, `GetSettings`,
//! `GetSecrets`, `UpdateUnsaved`, `Update`, `Save`, `Delete`, `RequestScan`,
//! `GetAllAccessPoints`, the device `StateChanged` signal and a few
//! properties.
//!
//! Plain method calls, no generated proxies: no property cache, no signal
//! subscription outside of an activation. Every call is bounded in time
//! (`DBUS_WAIT`): a NetworkManager that hangs gives an error, not a hang.

use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use tokio::time::{Instant, sleep, timeout};
use zbus::zvariant::{
    DynamicDeserialize, DynamicType, ObjectPath, OwnedObjectPath, OwnedValue, Value,
};
use zbus::{Connection, MatchRule, Message, MessageStream};

use crate::network::{
    Attempt, ClientProfile, Failure, HotspotProfile, Known, Network, Outcome, Ssid, VisibleNetwork,
    WifiStatus, device_state,
};

const SERVICE: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM: &str = "org.freedesktop.NetworkManager";
const SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const ACCESS_POINT: &str = "org.freedesktop.NetworkManager.AccessPoint";
const IP4_CONFIG: &str = "org.freedesktop.NetworkManager.IP4Config";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Longest wait for an answer of D-Bus (zbus has no timeout of its own).
pub const DBUS_WAIT: Duration = Duration::from_secs(25);
/// How often `nabz-wifi run` looks again for a missing Wi-Fi device: as
/// soon as systemd restarted it before (`RestartSec=5`).
pub const DEVICE_POLL: Duration = Duration::from_secs(5);
/// How often the wait for a missing Wi-Fi device is logged again: still
/// in a short journal, without filling it.
const DEVICE_REMINDER: Duration = Duration::from_secs(10 * 60);

/// `NMDeviceType` of a Wi-Fi device.
const DEVICE_TYPE_WIFI: u32 = 2;
/// Connection id of the access point of nabz-wifi: the only connection it
/// deletes, with the failed ones of the portal.
pub const HOTSPOT_ID: &str = "nabz-wifi-ap";
/// Address of the rabbit on its access point (comitup's, `nm.make_hotspot`).
pub const HOTSPOT_ADDRESS: &str = "10.41.0.1";

/// Settings of a connection, as `GetSettings` returns them.
pub type Settings = HashMap<String, HashMap<String, OwnedValue>>;
/// Settings of a new connection, for `AddConnectionUnsaved`.
pub type NewSettings = HashMap<&'static str, HashMap<&'static str, Value<'static>>>;

/// The settings group of the Wi-Fi password.
const SECURITY: &str = "802-11-wireless-security";

/// A join of the portal in progress, undone if it fails or if nabz-wifi
/// stops before its end. No `Debug`: `Updated` holds a password.
enum Pending {
    /// A new connection, in memory: deleted.
    New(OwnedObjectPath),
    /// A known connection of the same network, changed in memory: its
    /// settings of before, secrets included, are put back.
    Updated(OwnedObjectPath, Settings),
}

/// The Wi-Fi device of NetworkManager.
pub struct Nm {
    connection: Connection,
    /// Object path of the device.
    device: OwnedObjectPath,
    /// Its interface name (wlan0).
    pub interface: String,
    /// Version of NetworkManager, for the logs.
    pub version: String,
    /// The join in progress, undone if nabz-wifi stops before its end.
    pending: Mutex<Option<Pending>>,
    /// The status of the last active connection seen: its settings are read
    /// again only when it changes.
    last_active: Mutex<Option<(OwnedObjectPath, WifiStatus)>>,
}

impl Nm {
    /// Connects to the system bus and finds the Wi-Fi device: `interface`,
    /// or the first one if empty. If it is missing (none on a rabbit
    /// emulated by qemu, a late wlan0 on a real one): an error, or with
    /// `poll`, a new look every `poll` until it appears. An error of
    /// NetworkManager ends the wait.
    pub async fn connect(interface: &str, poll: Option<Duration>) -> Result<Nm> {
        let connection = timeout(DBUS_WAIT, Connection::system())
            .await
            .map_err(|_| anyhow!("no answer of the system D-Bus"))?
            .context("connecting to the system D-Bus")?;
        let missing = if interface.is_empty() {
            "no Wi-Fi device in NetworkManager".to_owned()
        } else {
            format!("no Wi-Fi device {interface} in NetworkManager")
        };
        let find = async || wifi_device(&connection, interface).await;
        let (device, interface) = match poll {
            Some(poll) => wait_for(poll, &missing, find).await?,
            None => find().await?.context(missing)?,
        };
        // After the wait: the version of the NetworkManager that answered.
        let version = call(&connection, NM_PATH, PROPERTIES, "Get", &(NM, "Version"))
            .await
            .ok()
            .and_then(|v: OwnedValue| as_str(&v).map(str::to_owned))
            .unwrap_or_default();
        Ok(Nm {
            connection,
            device,
            interface,
            version,
            pending: Mutex::new(None),
            last_active: Mutex::new(None),
        })
    }

    async fn call_raw<B>(
        &self,
        path: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<Message>
    where
        B: serde::Serialize + DynamicType,
    {
        call_raw(&self.connection, SERVICE, path, interface, method, body).await
    }

    async fn call<B, R>(&self, path: &str, interface: &str, method: &str, body: &B) -> Result<R>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        call(&self.connection, path, interface, method, body).await
    }

    async fn property(&self, path: &str, interface: &str, name: &str) -> Result<OwnedValue> {
        self.call(path, PROPERTIES, "Get", &(interface, name)).await
    }

    /// The connection to the system bus, also for Avahi (alias.rs).
    pub fn bus(&self) -> &Connection {
        &self.connection
    }

    /// The IPv4 address of the device: the first of its IP4Config, None
    /// without one (not connected).
    pub async fn ipv4(&self) -> Result<Option<Ipv4Addr>> {
        let config = self
            .property(self.device.as_str(), DEVICE, "Ip4Config")
            .await?;
        let Some(path) = as_path(&config).filter(|path| *path != "/") else {
            return Ok(None);
        };
        let path = path.to_owned();
        let data = self.property(&path, IP4_CONFIG, "AddressData").await?;
        Ok(first_address(&data))
    }

    async fn device_state(&self) -> Result<u32> {
        let state = self.property(self.device.as_str(), DEVICE, "State").await?;
        as_u32(&state).context("device State is not a u32")
    }

    /// The active connection of the device ("/" if none).
    async fn active_connection(&self) -> Result<OwnedObjectPath> {
        let active = self
            .property(self.device.as_str(), DEVICE, "ActiveConnection")
            .await?;
        match inner(&active) {
            Value::ObjectPath(path) => Ok(path.clone().into()),
            _ => bail!("device ActiveConnection is not a path"),
        }
    }

    async fn settings(&self, connection: &str) -> Result<Settings> {
        self.call(connection, CONNECTION, "GetSettings", &()).await
    }

    /// The settings of the connection behind an active connection.
    async fn active_settings(&self, active: &str) -> Result<Settings> {
        let connection = self.property(active, ACTIVE, "Connection").await?;
        let connection = as_path(&connection).context("active Connection is not a path")?;
        self.settings(connection).await
    }

    async fn delete(&self, connection: &str) {
        match self.call_raw(connection, CONNECTION, "Delete", &()).await {
            Ok(_) => tracing::info!(connection, "connection deleted"),
            Err(error) => tracing::warn!(connection, error = format!("{error:#}"), "cannot delete"),
        }
    }

    fn last_active(&self) -> std::sync::MutexGuard<'_, Option<(OwnedObjectPath, WifiStatus)>> {
        self.last_active
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The unique name of NetworkManager on the bus: its signals only are
    /// followed (anybody on the bus can send a signal).
    async fn name_owner(&self) -> Result<String> {
        let reply = call_raw(
            &self.connection,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetNameOwner",
            &(SERVICE,),
        )
        .await?;
        reply
            .body()
            .deserialize::<String>()
            .context("reply of GetNameOwner")
    }

    /// The settings of a connection with its Wi-Fi password, to put them
    /// back. None if the password cannot be read (kept by an agent, for
    /// instance): such a connection is not touched.
    async fn settings_with_secrets(&self, connection: &str) -> Option<Settings> {
        let mut settings = match self.settings(connection).await {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(
                    connection,
                    error = format!("{error:#}"),
                    "settings unreadable"
                );
                return None;
            }
        };
        if settings.contains_key(SECURITY) {
            let secrets: Settings = match self
                .call(connection, CONNECTION, "GetSecrets", &(SECURITY,))
                .await
            {
                Ok(secrets) => secrets,
                Err(error) => {
                    tracing::warn!(
                        connection,
                        error = format!("{error:#}"),
                        "secrets unreadable"
                    );
                    return None;
                }
            };
            for (group, values) in secrets {
                settings.entry(group).or_default().extend(values);
            }
        }
        Some(settings)
    }

    /// A known connection of the network, with the password of the portal:
    /// saved on success, its settings of before put back on failure.
    async fn join_known(
        &self,
        existing: &Known,
        before: Settings,
        profile: &ClientProfile,
        wait: Duration,
    ) -> Result<Outcome> {
        let path = existing.path.clone();
        let changed = updated_settings(&before, profile)?;
        self.call_raw(path.as_str(), CONNECTION, "UpdateUnsaved", &(&changed,))
            .await?;
        *self.pending() = Some(Pending::Updated(path.clone(), before));
        tracing::info!(id = ?existing.id, "known connection updated, in memory");
        self.finish_join(path, &existing.id, wait).await
    }

    /// A new connection, in memory: saved on success, deleted on failure.
    async fn join_new(
        &self,
        profile: &ClientProfile,
        ids: &[String],
        wait: Duration,
    ) -> Result<Outcome> {
        let id = new_connection_id(&profile.ssid, ids);
        let settings = client_settings(profile, &id, &self.interface, &new_uuid());
        let path: OwnedObjectPath = self
            .call(
                SETTINGS_PATH,
                SETTINGS,
                "AddConnectionUnsaved",
                &(settings,),
            )
            .await?;
        *self.pending() = Some(Pending::New(path.clone()));
        tracing::info!(%id, connection = path.as_str(), "new connection, in memory");
        self.finish_join(path, &id, wait).await
    }

    /// Activates the connection of a join: saved on success, undone on
    /// failure.
    async fn finish_join(
        &self,
        path: OwnedObjectPath,
        id: &str,
        wait: Duration,
    ) -> Result<Outcome> {
        let outcome = self.activate_path(path.as_str(), wait).await;
        let pending = self.pending().take();
        if outcome.as_ref().is_ok_and(|o| *o == Outcome::Activated) {
            match self.call_raw(path.as_str(), CONNECTION, "Save", &()).await {
                Ok(_) => tracing::info!(id, "connection saved"),
                // Still up, but forgotten at the next start.
                Err(error) => {
                    tracing::error!(id, error = format!("{error:#}"), "connection not saved");
                }
            }
        } else {
            self.undo(pending).await;
        }
        outcome
    }

    /// Undoes a join: deletes its new connection, or puts back the settings
    /// of the known one (`Update`: on disk too, as they were).
    async fn undo(&self, pending: Option<Pending>) {
        match pending {
            None => {}
            Some(Pending::New(path)) => self.delete(path.as_str()).await,
            Some(Pending::Updated(path, before)) => {
                match self
                    .call_raw(path.as_str(), CONNECTION, "Update", &(&before,))
                    .await
                {
                    Ok(_) => tracing::info!(connection = path.as_str(), "connection put back"),
                    Err(error) => tracing::error!(
                        connection = path.as_str(),
                        error = format!("{error:#}"),
                        "connection not put back"
                    ),
                }
            }
        }
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Activates a connection on the device and follows its `StateChanged`
    /// signals until it is up, fails or `wait` runs out.
    ///
    /// After `wait`, the activation is left to NetworkManager, not canceled:
    /// `DeactivateConnection` is a user request, and NetworkManager 1.30 then
    /// blocks the autoconnect of the connection ("blocking autoconnect …
    /// by user request", `nm-policy.c`) until it is activated by hand. The
    /// next activation (another known network, or the access point) replaces
    /// it anyway.
    async fn activate_path(&self, connection: &str, wait: Duration) -> Result<Outcome> {
        // Subscribed before the activation: no signal is missed.
        let owner = self.name_owner().await?;
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(DEVICE)?
            .member("StateChanged")?
            .path(self.device.as_str())?
            .sender(owner.as_str())?
            .build();
        let mut signals = timeout(
            DBUS_WAIT,
            MessageStream::for_match_rule(rule, &self.connection, Some(64)),
        )
        .await
        .map_err(|_| anyhow!("subscribing to the device signals: no answer"))?
        .context("subscribing to the device signals")?;
        let active: OwnedObjectPath = self
            .call(
                NM_PATH,
                NM,
                "ActivateConnection",
                &(
                    ObjectPath::try_from(connection)?,
                    &*self.device,
                    ObjectPath::try_from("/")?,
                ),
            )
            .await?;
        let follow = async {
            let mut attempt = Attempt::default();
            while let Some(message) = signals.next().await {
                let message = message.context("device signal")?;
                let (state, old, reason): (u32, u32, u32) = message.body().deserialize()?;
                tracing::debug!(state, old, reason, "device state");
                if let Some(outcome) = attempt.on_state(state, reason) {
                    return Ok(outcome);
                }
            }
            bail!("end of the D-Bus signals")
        };
        match timeout(wait, follow).await {
            Ok(Ok(Outcome::Activated)) => {
                // NetworkManager may have chosen another connection meanwhile.
                if self.active_connection().await? == active {
                    Ok(Outcome::Activated)
                } else {
                    Ok(Outcome::Failed(Failure::Replaced))
                }
            }
            Ok(outcome) => outcome,
            Err(_) => Ok(Outcome::Failed(Failure::Timeout)),
        }
    }
}

/// A method call to `destination`, bounded by `DBUS_WAIT`.
pub(crate) async fn call_raw<B>(
    connection: &Connection,
    destination: &str,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> Result<Message>
where
    B: serde::Serialize + DynamicType,
{
    let call = connection.call_method(Some(destination), path, Some(interface), method, body);
    timeout(DBUS_WAIT, call)
        .await
        .map_err(|_| anyhow!("{interface}.{method} on {path}: no answer"))?
        .with_context(|| format!("{interface}.{method} on {path}"))
}

/// The Wi-Fi device `interface` (the first one if empty): its object path
/// and its interface name; None if NetworkManager has none. A device gone
/// between `GetDevices` and its properties is skipped.
async fn wifi_device(
    connection: &Connection,
    interface: &str,
) -> Result<Option<(OwnedObjectPath, String)>> {
    let devices: Vec<OwnedObjectPath> = call(connection, NM_PATH, NM, "GetDevices", &()).await?;
    for device in devices {
        let property = async |name: &str| -> Result<OwnedValue> {
            call(
                connection,
                device.as_str(),
                PROPERTIES,
                "Get",
                &(DEVICE, name),
            )
            .await
        };
        let Ok(kind) = property("DeviceType").await else {
            continue;
        };
        if as_u32(&kind) != Some(DEVICE_TYPE_WIFI) {
            continue;
        }
        let Ok(name) = property("Interface").await else {
            continue;
        };
        let name = as_str(&name).unwrap_or_default().to_owned();
        if interface.is_empty() || name == interface {
            return Ok(Some((device, name)));
        }
    }
    Ok(None)
}

/// Calls `find` every `poll` until it finds something; logs `missing` at
/// the first miss, then every `DEVICE_REMINDER`. An error from `find` ends
/// the wait.
async fn wait_for<T>(
    poll: Duration,
    missing: &str,
    mut find: impl AsyncFnMut() -> Result<Option<T>>,
) -> Result<T> {
    let mut logged: Option<Instant> = None;
    loop {
        if let Some(found) = find().await? {
            return Ok(found);
        }
        if logged.is_none_or(|at| at.elapsed() >= DEVICE_REMINDER) {
            tracing::warn!(every = ?poll, "{missing}, waiting for it");
            logged = Some(Instant::now());
        }
        sleep(poll).await;
    }
}

/// All the connections, with their settings; an unreadable one (gone
/// meanwhile, for instance) is skipped. As `read_networks` in
/// `src/commands/journal.rs` of nabz.
async fn all_settings(connection: &Connection) -> Result<Vec<(OwnedObjectPath, Settings)>> {
    let paths: Vec<OwnedObjectPath> =
        call(connection, SETTINGS_PATH, SETTINGS, "ListConnections", &()).await?;
    let mut all = Vec::new();
    for path in paths {
        match call(connection, path.as_str(), CONNECTION, "GetSettings", &()).await {
            Ok(settings) => all.push((path, settings)),
            Err(error) => tracing::debug!(error = format!("{error:#}"), "connection skipped"),
        }
    }
    Ok(all)
}

/// Forgets every Wi-Fi network known to NetworkManager (`nabz-wifi
/// hand-over`): every Wi-Fi profile ([`to_forget`]) is deleted, its password
/// with it (the keyfile of /etc/NetworkManager/system-connections). Never
/// an Ethernet connection nor our access point, and no Wi-Fi device
/// needed: a rabbit on Ethernet forgets its Wi-Fi all the same. Deleting
/// the active one cuts the Wi-Fi at once. How many were forgotten; an error
/// if one of them is still there, after trying all of them.
pub async fn forget_known() -> Result<usize> {
    let connection = timeout(DBUS_WAIT, Connection::system())
        .await
        .map_err(|_| anyhow!("no answer of the system D-Bus"))?
        .context("connecting to the system D-Bus")?;
    let mut forgotten = 0;
    let mut kept = Vec::new();
    for (path, settings) in all_settings(&connection).await? {
        if !to_forget(&settings) {
            continue;
        }
        let id = setting(&settings, "connection", "id")
            .and_then(as_str)
            .unwrap_or_default()
            .to_owned();
        match call_raw(
            &connection,
            SERVICE,
            path.as_str(),
            CONNECTION,
            "Delete",
            &(),
        )
        .await
        {
            Ok(_) => {
                tracing::info!(%id, "network forgotten");
                forgotten += 1;
            }
            Err(error) => {
                tracing::error!(%id, error = format!("{error:#}"), "cannot forget");
                kept.push(id);
            }
        }
    }
    if !kept.is_empty() {
        bail!("networks not forgotten: {}", kept.join(", "));
    }
    Ok(forgotten)
}

/// A profile the hand-over deletes: every Wi-Fi one (client, ad hoc, mesh,
/// an access point of comitup…), with or without a readable SSID: each may
/// keep a password. Our access point alone is kept: unsaved, it holds no
/// password of the user, and it may be on the air.
pub fn to_forget(settings: &Settings) -> bool {
    setting(settings, "connection", "type").and_then(as_str) == Some("802-11-wireless")
        && !is_our_hotspot(settings)
}

/// A method call to NetworkManager, its answer deserialized.
async fn call<B, R>(
    connection: &Connection,
    path: &str,
    interface: &str,
    method: &str,
    body: &B,
) -> Result<R>
where
    B: serde::Serialize + DynamicType,
    R: for<'d> DynamicDeserialize<'d>,
{
    let reply = call_raw(connection, SERVICE, path, interface, method, body).await?;
    reply
        .body()
        .deserialize::<R>()
        .with_context(|| format!("reply of {interface}.{method}"))
}

/// The result of a scan: a refused `RequestScan` (access point mode, or
/// just after another scan) with nothing listed is a failed scan, not
/// "nothing in sight": all the known networks are tried then.
pub fn scan_result(
    refused: Option<anyhow::Error>,
    seen: Vec<VisibleNetwork>,
) -> Result<Vec<VisibleNetwork>> {
    match refused {
        Some(error) if seen.is_empty() => Err(error.context("scan refused, nothing listed")),
        _ => Ok(seen),
    }
}

impl Network for Nm {
    async fn status(&self) -> Result<WifiStatus> {
        use device_state::*;
        Ok(match self.device_state().await? {
            ACTIVATED => {
                let active = self.active_connection().await?;
                let cached = self
                    .last_active()
                    .as_ref()
                    .and_then(|(path, status)| (*path == active).then(|| status.clone()));
                match cached {
                    Some(status) => status,
                    None if active.as_str() == "/" => WifiStatus::Disconnected,
                    None => {
                        let settings = self.active_settings(active.as_str()).await?;
                        let status = match (mode(&settings), ssid(&settings)) {
                            (Some("ap"), _) => WifiStatus::AccessPoint,
                            (_, Some(ssid)) => WifiStatus::Client(ssid),
                            _ => WifiStatus::Disconnected,
                        };
                        *self.last_active() = Some((active, status.clone()));
                        status
                    }
                }
            }
            PREPARE..=SECONDARIES | DEACTIVATING => WifiStatus::Disconnected,
            _ => WifiStatus::Disconnected,
        })
    }

    async fn scan(&self) -> Result<Vec<VisibleNetwork>> {
        let last_scan = async || -> Option<i64> {
            let value = self
                .property(self.device.as_str(), WIRELESS, "LastScan")
                .await
                .ok()?;
            match inner(&value) {
                Value::I64(time) => Some(*time),
                _ => None,
            }
        };
        let before = last_scan().await;
        let options = (HashMap::<&str, Value>::new(),);
        let refused = match self
            .call_raw(self.device.as_str(), WIRELESS, "RequestScan", &options)
            .await
        {
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "scan refused");
                Some(error)
            }
            Ok(_) => {
                let deadline = Instant::now() + SCAN_WAIT;
                while Instant::now() < deadline && last_scan().await == before {
                    sleep(Duration::from_millis(500)).await;
                }
                None
            }
        };
        let paths: Vec<OwnedObjectPath> = self
            .call(self.device.as_str(), WIRELESS, "GetAllAccessPoints", &())
            .await?;
        let mut seen = Vec::new();
        for path in paths {
            // An access point may vanish between the list and its reading.
            let properties: HashMap<String, OwnedValue> = match self
                .call(path.as_str(), PROPERTIES, "GetAll", &(ACCESS_POINT,))
                .await
            {
                Ok(properties) => properties,
                Err(error) => {
                    tracing::debug!(error = format!("{error:#}"), "access point skipped");
                    continue;
                }
            };
            if let Some(network) = visible_network(&properties) {
                seen.push(network);
            }
        }
        scan_result(refused, seen)
    }

    async fn known(&self) -> Result<Vec<Known>> {
        let all = all_settings(&self.connection).await?;
        Ok(all
            .iter()
            .filter_map(|(path, settings)| known_from_settings(path, settings))
            .collect())
    }

    async fn activate(&self, known: &Known, wait: Duration) -> Result<Outcome> {
        self.activate_path(known.path.as_str(), wait).await
    }

    /// The network given on the portal. A known connection of the same
    /// network (the most recent) is updated, in memory until it works: the
    /// connection that worked is never lost to a wrong password. Without one,
    /// or if its password cannot be read back, a new connection is made.
    async fn join(&self, profile: &ClientProfile, wait: Duration) -> Result<Outcome> {
        let known = self.known().await?;
        if let Some(existing) = known_for(&known, &profile.ssid) {
            if let Some(before) = self.settings_with_secrets(existing.path.as_str()).await {
                return self.join_known(existing, before, profile, wait).await;
            }
            tracing::warn!(id = ?existing.id, "password unreadable: new connection");
        }
        let ids: Vec<String> = known.into_iter().map(|k| k.id).collect();
        self.join_new(profile, &ids, wait).await
    }

    async fn forget_join(&self) {
        let pending = self.pending().take();
        if pending.is_some() {
            tracing::info!("join interrupted");
        }
        self.undo(pending).await;
    }

    async fn start_hotspot(&self, profile: &HotspotProfile, wait: Duration) -> Result<Outcome> {
        for (path, settings) in all_settings(&self.connection).await? {
            if is_our_hotspot(&settings) {
                self.delete(path.as_str()).await;
            }
        }
        let settings = hotspot_settings(profile, &self.interface, &new_uuid());
        let path: OwnedObjectPath = self
            .call(
                SETTINGS_PATH,
                SETTINGS,
                "AddConnectionUnsaved",
                &(settings,),
            )
            .await?;
        self.activate_path(path.as_str(), wait).await
    }

    /// Up or still activating: an access point on the device is
    /// deactivated (ours, or a leftover of comitup).
    async fn stop_hotspot(&self) -> Result<()> {
        let active = self.active_connection().await?;
        if active.as_str() == "/"
            || mode(&self.active_settings(active.as_str()).await?) != Some("ap")
        {
            return Ok(());
        }
        tracing::info!("access point stopped");
        self.call_raw(NM_PATH, NM, "DeactivateConnection", &(&*active,))
            .await?;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline && self.active_connection().await? == active {
            sleep(Duration::from_millis(500)).await;
        }
        Ok(())
    }
}

/// How long to wait for the results of a scan.
const SCAN_WAIT: Duration = Duration::from_secs(10);

/// The value inside a variant (`Get` may return one wrapped).
fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(boxed) => inner(boxed),
        other => other,
    }
}

fn as_u32(value: &Value) -> Option<u32> {
    match inner(value) {
        Value::U32(n) => Some(*n),
        _ => None,
    }
}

fn as_str<'a>(value: &'a Value<'a>) -> Option<&'a str> {
    match inner(value) {
        Value::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

fn as_path<'a>(value: &'a Value<'a>) -> Option<&'a str> {
    match inner(value) {
        Value::ObjectPath(path) => Some(path.as_str()),
        _ => None,
    }
}

/// The first `address` of an `AddressData` (`aa{sv}`), if it is IPv4.
fn first_address(value: &Value) -> Option<Ipv4Addr> {
    let Value::Array(entries) = inner(value) else {
        return None;
    };
    let Value::Dict(first) = entries.iter().next()? else {
        return None;
    };
    first
        .iter()
        .find(|(key, _)| as_str(key) == Some("address"))
        .and_then(|(_, address)| as_str(address)?.parse().ok())
}

fn as_bytes(value: &Value) -> Option<Vec<u8>> {
    match inner(value) {
        Value::Array(array) => array
            .iter()
            .map(|item| match item {
                Value::U8(byte) => Some(*byte),
                _ => None,
            })
            .collect(),
        _ => None,
    }
}

fn setting<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a Value<'static>> {
    settings.get(group)?.get(key).map(|value| &**value)
}

fn mode(settings: &Settings) -> Option<&str> {
    setting(settings, "802-11-wireless", "mode").and_then(as_str)
}

fn ssid(settings: &Settings) -> Option<Ssid> {
    setting(settings, "802-11-wireless", "ssid")
        .and_then(as_bytes)
        .and_then(Ssid::new)
}

/// A Wi-Fi client connection (the mode is infrastructure when absent).
/// `/journal` of nabz tells them the same way, to mask their names
/// (`network_names` in `src/commands/journal.rs`): keep both in step.
pub fn known_from_settings(path: &OwnedObjectPath, settings: &Settings) -> Option<Known> {
    let kind = setting(settings, "connection", "type").and_then(as_str)?;
    if kind != "802-11-wireless" || !matches!(mode(settings), None | Some("infrastructure")) {
        return None;
    }
    Some(Known {
        path: path.clone(),
        id: setting(settings, "connection", "id")
            .and_then(as_str)
            .unwrap_or_default()
            .to_owned(),
        ssid: ssid(settings)?,
        timestamp: match setting(settings, "connection", "timestamp").map(inner) {
            Some(Value::U64(time)) => *time,
            _ => 0,
        },
        hidden: matches!(
            setting(settings, "802-11-wireless", "hidden").map(inner),
            Some(Value::Bool(true))
        ),
    })
}

/// Our access point: its id and the mode ap (never a connection of the user).
pub fn is_our_hotspot(settings: &Settings) -> bool {
    setting(settings, "connection", "id").and_then(as_str) == Some(HOTSPOT_ID)
        && mode(settings) == Some("ap")
}

/// A network seen, from the D-Bus properties of its access point; None for
/// a hidden one.
pub fn visible_network(properties: &HashMap<String, OwnedValue>) -> Option<VisibleNetwork> {
    let ssid = properties
        .get("Ssid")
        .and_then(|v| as_bytes(v))
        .and_then(Ssid::new)?;
    let number = |name: &str| properties.get(name).and_then(|v| as_u32(v)).unwrap_or(0);
    let strength = match properties.get("Strength").map(|v| inner(v)) {
        Some(Value::U8(strength)) => (*strength).min(100),
        _ => 0,
    };
    // NM_802_11_AP_FLAGS_PRIVACY, or any WPA/RSN flag.
    let secured = number("Flags") & 1 != 0 || number("WpaFlags") != 0 || number("RsnFlags") != 0;
    Some(VisibleNetwork {
        ssid,
        strength,
        secured,
    })
}

/// The known connection to update for a network given on the portal: the
/// most recently used of that network.
pub fn known_for<'a>(known: &'a [Known], ssid: &Ssid) -> Option<&'a Known> {
    known
        .iter()
        .filter(|k| k.ssid == *ssid)
        .max_by_key(|k| k.timestamp)
}

/// The settings of a known connection with the password of the portal
/// (none: open network). The rest is kept as it was: name, addresses,
/// autoconnect, and `hidden` (typed in the hidden field because the network
/// was out of sight at the scan, it is not necessarily hidden).
pub fn updated_settings(before: &Settings, profile: &ClientProfile) -> Result<Settings> {
    let mut settings = before.clone();
    let wireless = settings.entry("802-11-wireless".to_owned()).or_default();
    match &profile.psk {
        Some(psk) => {
            wireless.insert(
                "security".to_owned(),
                OwnedValue::try_from(Value::from(SECURITY))?,
            );
            let mut security = HashMap::new();
            for (key, value) in [
                ("key-mgmt", "wpa-psk"),
                ("auth-alg", "open"),
                ("psk", psk.as_str()),
            ] {
                security.insert(key.to_owned(), OwnedValue::try_from(Value::from(value))?);
            }
            settings.insert(SECURITY.to_owned(), security);
        }
        None => {
            wireless.remove("security");
            settings.remove(SECURITY);
        }
    }
    Ok(settings)
}

/// The id of a new connection: its name, unless a known connection already
/// has it.
pub fn new_connection_id(ssid: &Ssid, existing: &[String]) -> String {
    let name = ssid.display();
    if existing.contains(&name) {
        format!("{name} (nabz-wifi)")
    } else {
        name
    }
}

/// A random UUID (version 4).
pub fn new_uuid() -> String {
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        fastrand::u32(..),
        fastrand::u16(..),
        fastrand::u16(..) & 0x0fff,
        (fastrand::u16(..) & 0x3fff) | 0x8000,
        fastrand::u64(..) & 0xffff_ffff_ffff,
    )
}

/// A client connection as comitup made them (`nm.make_connection_for`):
/// DHCP, IPv6 link-local, WPA-PSK when there is a password.
pub fn client_settings(
    profile: &ClientProfile,
    id: &str,
    interface: &str,
    uuid: &str,
) -> NewSettings {
    let mut wireless = HashMap::from([
        ("ssid", Value::from(profile.ssid.as_bytes().to_vec())),
        ("mode", Value::from("infrastructure")),
    ]);
    if profile.hidden {
        wireless.insert("hidden", Value::from(true));
    }
    let mut settings = HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Value::from(id.to_owned())),
                ("uuid", Value::from(uuid.to_owned())),
                ("type", Value::from("802-11-wireless")),
                ("autoconnect", Value::from(true)),
                ("interface-name", Value::from(interface.to_owned())),
            ]),
        ),
        ("ipv4", HashMap::from([("method", Value::from("auto"))])),
        (
            "ipv6",
            HashMap::from([("method", Value::from("link-local"))]),
        ),
    ]);
    if let Some(psk) = &profile.psk {
        wireless.insert("security", Value::from("802-11-wireless-security"));
        settings.insert(
            "802-11-wireless-security",
            HashMap::from([
                ("key-mgmt", Value::from("wpa-psk")),
                ("auth-alg", Value::from("open")),
                ("psk", Value::from(psk.as_str().to_owned())),
            ]),
        );
    }
    settings.insert("802-11-wireless", wireless);
    settings
}

/// The access point, as comitup's (`nm.make_hotspot`): open (or WPA-PSK),
/// 2.4 GHz, fixed address 10.41.0.1/24 (`manual`); nabz-wifi runs dnsmasq for
/// DHCP and DNS. Not `shared`: NetworkManager 1.30 needs iptables for it, and
/// the rabbit only has nft.
pub fn hotspot_settings(profile: &HotspotProfile, interface: &str, uuid: &str) -> NewSettings {
    let address = HashMap::from([
        ("address", Value::from(HOTSPOT_ADDRESS)),
        ("prefix", Value::from(24u32)),
    ]);
    let mut wireless = HashMap::from([
        ("ssid", Value::from(profile.ssid.as_bytes().to_vec())),
        ("mode", Value::from("ap")),
        ("band", Value::from("bg")),
    ]);
    let mut settings = HashMap::from([
        (
            "connection",
            HashMap::from([
                ("id", Value::from(HOTSPOT_ID)),
                ("uuid", Value::from(uuid.to_owned())),
                ("type", Value::from("802-11-wireless")),
                ("autoconnect", Value::from(false)),
                ("interface-name", Value::from(interface.to_owned())),
            ]),
        ),
        (
            "ipv4",
            HashMap::from([
                ("method", Value::from("manual")),
                ("address-data", Value::from(vec![address])),
            ]),
        ),
        ("ipv6", HashMap::from([("method", Value::from("ignore"))])),
    ]);
    if let Some(psk) = &profile.psk {
        wireless.insert("security", Value::from("802-11-wireless-security"));
        settings.insert(
            "802-11-wireless-security",
            HashMap::from([
                ("key-mgmt", Value::from("wpa-psk")),
                ("psk", Value::from(psk.as_str().to_owned())),
            ]),
        );
    }
    settings.insert("802-11-wireless", wireless);
    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::Psk;
    use crate::network::tests::ssid as name;

    /// No device yet: looked for again every `poll`, found on the third
    /// look, two polls later.
    #[tokio::test(start_paused = true)]
    async fn the_wait_for_a_late_device() -> Result<()> {
        let start = Instant::now();
        let mut looks = 0;
        let found = wait_for(DEVICE_POLL, "no Wi-Fi device", async || {
            looks += 1;
            Ok((looks == 3).then_some("wlan0"))
        })
        .await?;
        assert_eq!((found, looks), ("wlan0", 3));
        assert_eq!(start.elapsed(), 2 * DEVICE_POLL);
        Ok(())
    }

    /// An error from NetworkManager ends the wait, as it ends `connect`
    /// without `poll`.
    #[tokio::test(start_paused = true)]
    async fn an_error_ends_the_wait() {
        let result: Result<()> = wait_for(DEVICE_POLL, "no Wi-Fi device", async || {
            bail!("GetDevices: no answer")
        })
        .await;
        let error = result.err().map(|e| format!("{e:#}"));
        assert_eq!(error.as_deref(), Some("GetDevices: no answer"));
    }

    /// AddressData as NetworkManager gives it: a list of dictionaries,
    /// their values in variants; the first address counts.
    #[test]
    fn the_first_ipv4_address() {
        let entry = |address: &str| {
            HashMap::from([
                (
                    "address".to_owned(),
                    Value::Value(Box::new(Value::from(address.to_owned()))),
                ),
                ("prefix".to_owned(), Value::Value(Box::new(Value::U32(24)))),
            ])
        };
        let data = Value::from(vec![entry("192.0.2.7"), entry("192.0.2.8")]);
        assert_eq!(first_address(&data), Some(Ipv4Addr::new(192, 0, 2, 7)));
        let none: Vec<HashMap<String, Value>> = vec![];
        assert_eq!(first_address(&Value::from(none)), None);
        assert_eq!(
            first_address(&Value::from(vec![entry("not an address")])),
            None
        );
        assert_eq!(first_address(&Value::U32(7)), None);
    }

    fn test_path(path: &'static str) -> OwnedObjectPath {
        ObjectPath::from_static_str_unchecked(path).into()
    }

    fn owned(value: Value<'static>) -> Result<OwnedValue> {
        Ok(OwnedValue::try_from(value)?)
    }

    fn settings(groups: Vec<(&str, Vec<(&str, Value<'static>)>)>) -> Result<Settings> {
        let mut all = Settings::new();
        for (group, entries) in groups {
            let mut map = HashMap::new();
            for (key, value) in entries {
                map.insert(key.to_owned(), owned(value)?);
            }
            all.insert(group.to_owned(), map);
        }
        Ok(all)
    }

    fn a_known(path: &'static str, ssid: &str, timestamp: u64) -> Known {
        Known {
            path: test_path(path),
            id: ssid.to_owned(),
            ssid: name(ssid),
            timestamp,
            hidden: false,
        }
    }

    #[test]
    fn the_known_connection_to_update_is_the_latest_of_the_network() {
        let known = [
            a_known("/c/1", "Freebox-34D521", 100),
            a_known("/c/2", "Livebox-6070", 300),
            a_known("/c/3", "Freebox-34D521", 200),
        ];
        let chosen = known_for(&known, &name("Freebox-34D521")).map(|k| k.path.as_str());
        assert_eq!(chosen, Some("/c/3"));
        assert!(known_for(&known, &name("SFR_D78F")).is_none());
    }

    fn a_secured_freebox() -> Result<Settings> {
        settings(vec![
            (
                "connection",
                vec![
                    ("type", Value::from("802-11-wireless")),
                    ("id", Value::from("Freebox-34D521")),
                    ("uuid", Value::from("f864b05d-4567-4fd3-bde4-b1512843cfcb")),
                    ("autoconnect", Value::from(true)),
                ],
            ),
            (
                "802-11-wireless",
                vec![
                    ("ssid", Value::from(b"Freebox-34D521".to_vec())),
                    ("mode", Value::from("infrastructure")),
                    ("security", Value::from(SECURITY)),
                ],
            ),
            (
                SECURITY,
                vec![
                    ("key-mgmt", Value::from("wpa-psk")),
                    ("psk", Value::from("ancien mot de passe")),
                    ("pmf", Value::from(1i32)),
                ],
            ),
            ("ipv4", vec![("method", Value::from("manual"))]),
        ])
    }

    fn text<'a>(settings: &'a Settings, group: &str, key: &str) -> Option<&'a str> {
        setting(settings, group, key).and_then(as_str)
    }

    #[test]
    fn a_known_connection_takes_the_new_password_and_keeps_the_rest() -> Result<()> {
        let before = a_secured_freebox()?;
        let profile = ClientProfile {
            ssid: name("Freebox-34D521"),
            psk: Some(Psk::parse("nouveau mot de passe")?),
            hidden: true,
        };
        let after = updated_settings(&before, &profile)?;
        assert_eq!(text(&after, SECURITY, "psk"), Some("nouveau mot de passe"));
        assert_eq!(text(&after, SECURITY, "key-mgmt"), Some("wpa-psk"));
        // The old group is replaced, not merged.
        assert!(setting(&after, SECURITY, "pmf").is_none());
        assert_eq!(
            text(&after, "connection", "uuid"),
            Some("f864b05d-4567-4fd3-bde4-b1512843cfcb")
        );
        assert_eq!(text(&after, "connection", "id"), Some("Freebox-34D521"));
        assert_eq!(text(&after, "ipv4", "method"), Some("manual"));
        // Typed in the hidden field: the connection does not become hidden.
        assert!(setting(&after, "802-11-wireless", "hidden").is_none());
        // The settings of before are untouched, to be put back.
        assert_eq!(text(&before, SECURITY, "psk"), Some("ancien mot de passe"));
        Ok(())
    }

    #[test]
    fn a_known_connection_of_an_open_network_loses_its_password() -> Result<()> {
        let profile = ClientProfile {
            ssid: name("Freebox-34D521"),
            psk: None,
            hidden: false,
        };
        let after = updated_settings(&a_secured_freebox()?, &profile)?;
        assert!(!after.contains_key(SECURITY));
        assert!(setting(&after, "802-11-wireless", "security").is_none());
        assert_eq!(
            text(&after, "802-11-wireless", "mode"),
            Some("infrastructure")
        );
        Ok(())
    }

    #[test]
    fn client_connections() -> Result<()> {
        let freebox = settings(vec![
            (
                "connection",
                vec![
                    ("type", Value::from("802-11-wireless")),
                    ("id", Value::from("Freebox-34D521")),
                    ("timestamp", Value::from(1_700_000_000u64)),
                ],
            ),
            (
                "802-11-wireless",
                vec![("ssid", Value::from(b"Freebox-34D521".to_vec()))],
            ),
        ])?;
        let known = known_from_settings(&test_path("/c/1"), &freebox).context("a client")?;
        assert_eq!(known.id, "Freebox-34D521");
        assert_eq!(known.ssid, name("Freebox-34D521"));
        assert_eq!(known.timestamp, 1_700_000_000);
        assert!(!known.hidden);
        Ok(())
    }

    #[test]
    fn access_points_and_wired_connections_are_not_clients() -> Result<()> {
        let comitup = settings(vec![
            (
                "connection",
                vec![
                    ("type", Value::from("802-11-wireless")),
                    ("id", Value::from("Nabaztag-664-0000")),
                ],
            ),
            (
                "802-11-wireless",
                vec![
                    ("ssid", Value::from(b"Nabaztag-664".to_vec())),
                    ("mode", Value::from("ap")),
                ],
            ),
        ])?;
        assert_eq!(known_from_settings(&test_path("/c/2"), &comitup), None);
        // comitup's access point is not ours: never deleted.
        assert!(!is_our_hotspot(&comitup));
        let wired = settings(vec![(
            "connection",
            vec![("type", Value::from("802-3-ethernet"))],
        )])?;
        assert_eq!(known_from_settings(&test_path("/c/3"), &wired), None);
        Ok(())
    }

    /// The hand-over deletes every Wi-Fi profile, SSID or not, whatever its
    /// mode, but our access point; never a wired one.
    #[test]
    fn the_profiles_forgotten() -> Result<()> {
        let wifi = |mode: Option<&'static str>, ssid: Option<&[u8]>| {
            let mut wireless = Vec::new();
            if let Some(mode) = mode {
                wireless.push(("mode", Value::from(mode)));
            }
            if let Some(ssid) = ssid {
                wireless.push(("ssid", Value::from(ssid.to_vec())));
            }
            settings(vec![
                (
                    "connection",
                    vec![
                        ("type", Value::from("802-11-wireless")),
                        ("id", Value::from("Maison-Alice")),
                    ],
                ),
                ("802-11-wireless", wireless),
            ])
        };
        assert!(to_forget(&wifi(None, Some(b"Maison-Alice"))?));
        assert!(to_forget(&wifi(Some("infrastructure"), None)?), "no SSID");
        assert!(
            to_forget(&wifi(Some("infrastructure"), Some(b""))?),
            "empty SSID"
        );
        assert!(to_forget(&wifi(Some("adhoc"), Some(b"Maison-Alice"))?));
        assert!(to_forget(&wifi(Some("mesh"), Some(b"Maison-Alice"))?));
        assert!(
            to_forget(&wifi(Some("ap"), Some(b"Nabaztag-664"))?),
            "comitup"
        );
        let ours = settings(vec![
            (
                "connection",
                vec![
                    ("type", Value::from("802-11-wireless")),
                    ("id", Value::from(HOTSPOT_ID)),
                ],
            ),
            ("802-11-wireless", vec![("mode", Value::from("ap"))]),
        ])?;
        assert!(!to_forget(&ours), "our access point is kept");
        let wired = settings(vec![(
            "connection",
            vec![("type", Value::from("802-3-ethernet"))],
        )])?;
        assert!(!to_forget(&wired));
        Ok(())
    }

    #[test]
    fn our_access_point() -> Result<()> {
        let ours = settings(vec![
            ("connection", vec![("id", Value::from(HOTSPOT_ID))]),
            ("802-11-wireless", vec![("mode", Value::from("ap"))]),
        ])?;
        assert!(is_our_hotspot(&ours));
        // A client connection named like it by the user is kept.
        let client = settings(vec![
            ("connection", vec![("id", Value::from(HOTSPOT_ID))]),
            (
                "802-11-wireless",
                vec![("mode", Value::from("infrastructure"))],
            ),
        ])?;
        assert!(!is_our_hotspot(&client));
        Ok(())
    }

    #[test]
    fn the_properties_of_a_visible_network() -> Result<()> {
        let mut properties = HashMap::from([
            ("Ssid".to_owned(), owned(Value::from(b"Voisin".to_vec()))?),
            ("Strength".to_owned(), owned(Value::from(72u8))?),
            ("Flags".to_owned(), owned(Value::from(0u32))?),
            ("WpaFlags".to_owned(), owned(Value::from(0u32))?),
            ("RsnFlags".to_owned(), owned(Value::from(0x188u32))?),
        ]);
        let network = visible_network(&properties).context("a network")?;
        assert_eq!(
            (network.ssid, network.strength, network.secured),
            (name("Voisin"), 72, true)
        );
        properties.insert("RsnFlags".to_owned(), owned(Value::from(0u32))?);
        assert_eq!(visible_network(&properties).map(|n| n.secured), Some(false));
        properties.insert("Ssid".to_owned(), owned(Value::from(Vec::<u8>::new()))?);
        assert_eq!(visible_network(&properties), None);
        Ok(())
    }

    #[test]
    fn a_refused_scan_with_nothing_listed_is_a_failed_scan() {
        let seen = vec![VisibleNetwork {
            ssid: name("Freebox"),
            strength: 50,
            secured: true,
        }];
        assert!(scan_result(Some(anyhow!("refused")), vec![]).is_err());
        // NetworkManager still lists what it saw before: kept.
        assert!(scan_result(Some(anyhow!("refused")), seen.clone()).is_ok_and(|s| s.len() == 1));
        // A real scan that sees nothing: nothing in sight.
        assert!(scan_result(None, vec![]).is_ok_and(|s| s.is_empty()));
        assert!(scan_result(None, seen).is_ok());
    }

    #[test]
    fn connection_ids() {
        let existing = ["Freebox".to_owned()];
        assert_eq!(new_connection_id(&name("Voisin"), &existing), "Voisin");
        assert_eq!(
            new_connection_id(&name("Freebox"), &existing),
            "Freebox (nabz-wifi)"
        );
    }

    #[test]
    fn uuids() {
        let uuid = new_uuid();
        let parts: Vec<&str> = uuid.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('4'));
        assert!(matches!(
            parts[3].chars().next(),
            Some('8' | '9' | 'a' | 'b')
        ));
    }

    #[test]
    fn the_settings_of_a_new_client() -> Result<()> {
        let profile = ClientProfile {
            ssid: name("Caché"),
            psk: Some(Psk::parse("motdepasse")?),
            hidden: true,
        };
        let settings = client_settings(&profile, "Caché", "wlan0", "u");
        let wireless = &settings["802-11-wireless"];
        assert_eq!(wireless["ssid"], Value::from("Caché".as_bytes().to_vec()));
        assert_eq!(wireless["hidden"], Value::from(true));
        assert_eq!(
            wireless["security"],
            Value::from("802-11-wireless-security")
        );
        assert_eq!(
            settings["802-11-wireless-security"]["psk"],
            Value::from("motdepasse")
        );
        assert_eq!(
            settings["connection"]["interface-name"],
            Value::from("wlan0")
        );
        let open = ClientProfile {
            psk: None,
            hidden: false,
            ..profile
        };
        let settings = client_settings(&open, "Caché", "wlan0", "u");
        assert!(!settings.contains_key("802-11-wireless-security"));
        assert!(!settings["802-11-wireless"].contains_key("hidden"));
        Ok(())
    }

    #[test]
    fn a_protected_access_point() -> Result<()> {
        let profile = HotspotProfile {
            ssid: name("Nabaztag-664"),
            psk: Some(Psk::parse("motdepasse").context("a password")?),
        };
        let settings = hotspot_settings(&profile, "wlan0", "u");
        let security = &settings["802-11-wireless-security"];
        assert_eq!(security["key-mgmt"], Value::from("wpa-psk"));
        assert_eq!(security["psk"], Value::from("motdepasse"));
        assert_eq!(
            settings["802-11-wireless"]["security"],
            Value::from("802-11-wireless-security")
        );
        Ok(())
    }

    #[test]
    fn the_settings_of_the_access_point() {
        let profile = HotspotProfile {
            ssid: name("Nabaztag-664"),
            psk: None,
        };
        let settings = hotspot_settings(&profile, "wlan0", "u");
        assert_eq!(settings["connection"]["id"], Value::from(HOTSPOT_ID));
        assert_eq!(settings["connection"]["autoconnect"], Value::from(false));
        assert_eq!(settings["802-11-wireless"]["mode"], Value::from("ap"));
        assert_eq!(settings["ipv4"]["method"], Value::from("manual"));
        assert_eq!(settings["ipv6"]["method"], Value::from("ignore"));
        assert!(!settings.contains_key("802-11-wireless-security"));
    }
}
