//! BlueZ and BlueALSA on the system bus (zbus): plain method calls, the
//! signals the speaker follows, and the pairing agent. Every call is
//! bounded in time ([`DBUS_WAIT`]).
//!
//! The D-Bus policy of nabz (`nabz-enceinte-dbus.conf`) lets the user nabz
//! speak to `org.bluez` and `org.bluealsa`. Nothing of a phone is logged
//! here: neither its name (never read) nor its object path (its address is
//! in it).

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use futures_util::stream::{SelectAll, StreamExt};
use nabpresence::protocol::SPEAKER_ADAPTER as ADAPTER;
use tokio::time::timeout;
use zbus::zvariant::{
    DynamicDeserialize, DynamicType, ObjectPath, OwnedObjectPath, OwnedValue, Value,
};
use zbus::{Connection, MatchRule, Message, MessageStream};

use super::logic::{Event, Pcm, pairing_allowed};

pub const BLUEZ: &str = "org.bluez";
pub const BLUEALSA: &str = "org.bluealsa";
const ADAPTER1: &str = "org.bluez.Adapter1";
const DEVICE1: &str = "org.bluez.Device1";
const MEDIA_CONTROL1: &str = "org.bluez.MediaControl1";
const MEDIA_PLAYER1: &str = "org.bluez.MediaPlayer1";
const AGENT_MANAGER1: &str = "org.bluez.AgentManager1";
const BLUEALSA_MANAGER: &str = "/org/bluealsa";
const BLUEALSA_MANAGER1: &str = "org.bluealsa.Manager1";
const PCM1: &str = "org.bluealsa.PCM1";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
/// The object of the agent of nabz.
pub const AGENT: &str = "/org/nabz/enceinte/agent";
/// No screen, no keyboard: « Just Works », no code.
const CAPABILITY: &str = "NoInputNoOutput";
/// S16_LE in the formats of BlueALSA (signed, little endian, 16 bits).
pub const S16_LE: u16 = 0x8210;

/// The signals kept while the loop waits for a call (up to [`DBUS_WAIT`]):
/// beyond, the oldest are lost (a `PCMRemoved` lost leaves a phone playing
/// until nabd answers).
const SIGNALS_KEPT: usize = 256;

/// Longest wait for an answer of D-Bus (zbus has no timeout of its own).
pub const DBUS_WAIT: Duration = Duration::from_secs(10);

/// The properties of an interface, as D-Bus gives them.
pub type Properties = HashMap<String, OwnedValue>;

/// The value inside a variant (`Get` may return one wrapped).
pub(crate) fn inner<'a>(value: &'a Value<'a>) -> &'a Value<'a> {
    match value {
        Value::Value(boxed) => inner(boxed),
        other => other,
    }
}

fn text<'a>(properties: &'a Properties, key: &str) -> Option<&'a str> {
    match inner(properties.get(key)?) {
        Value::Str(text) => Some(text.as_str()),
        _ => None,
    }
}

fn path<'a>(properties: &'a Properties, key: &str) -> Option<&'a str> {
    match inner(properties.get(key)?) {
        Value::ObjectPath(path) => Some(path.as_str()),
        _ => None,
    }
}

fn boolean(properties: &Properties, key: &str) -> Option<bool> {
    match inner(properties.get(key)?) {
        Value::Bool(value) => Some(*value),
        _ => None,
    }
}

/// A number of any unsigned width (BlueALSA's are `y`, `q` or `u`).
fn number(properties: &Properties, key: &str) -> Option<u32> {
    match inner(properties.get(key)?) {
        Value::U8(value) => Some(u32::from(*value)),
        Value::U16(value) => Some(u32::from(*value)),
        Value::U32(value) => Some(*value),
        _ => None,
    }
}

/// The PCM of a phone that plays to the rabbit, from the properties of a
/// PCM of BlueALSA: an A2DP transport whose PCM is read (mode `source`),
/// S16_LE, 1 or 2 channels, a rate of SBC (`Sampling` in BlueALSA 4.0,
/// `Rate` after). Anything else (a PCM of another profile, another format):
/// None. `Running` missing counts as not running.
pub fn playable_pcm(properties: &Properties) -> Option<Pcm> {
    let transport = text(properties, "Transport")?;
    let rate = number(properties, "Rate").or_else(|| number(properties, "Sampling"))?;
    let channels = u8::try_from(number(properties, "Channels")?).ok()?;
    let playable = transport.starts_with("A2DP")
        && text(properties, "Mode")? == "source"
        && number(properties, "Format")? == u32::from(S16_LE)
        && (1..=2).contains(&channels)
        && nabclient::phone::RATES.contains(&rate);
    playable.then(|| Pcm {
        device: path(properties, "Device").unwrap_or_default().to_owned(),
        running: boolean(properties, "Running").unwrap_or(false),
        rate,
        channels,
    })
}

/// The events of a signal of BlueALSA or BlueZ (or of the bus itself: a
/// name that comes or goes).
pub fn events_of(message: &Message) -> Vec<Event> {
    let header = message.header();
    let (Some(member), Some(interface), Some(object)) =
        (header.member(), header.interface(), header.path())
    else {
        return Vec::new();
    };
    let object = object.as_str().to_owned();
    let body = message.body();
    match (interface.as_str(), member.as_str()) {
        ("org.freedesktop.DBus", "NameOwnerChanged") => {
            match body.deserialize::<(String, String, String)>() {
                Ok((name, _, owner)) => {
                    name_changed(&name, !owner.is_empty()).into_iter().collect()
                }
                Err(_) => Vec::new(),
            }
        }
        (BLUEALSA_MANAGER1, "PCMAdded") => {
            match body.deserialize::<(OwnedObjectPath, Properties)>() {
                Ok((pcm, properties)) => playable_pcm(&properties)
                    .map(|found| Event::Pcm {
                        path: pcm.as_str().to_owned(),
                        pcm: found,
                    })
                    .into_iter()
                    .collect(),
                Err(_) => Vec::new(),
            }
        }
        (BLUEALSA_MANAGER1, "PCMRemoved") => match body.deserialize::<(OwnedObjectPath,)>() {
            Ok((pcm,)) => vec![Event::PcmRemoved {
                path: pcm.as_str().to_owned(),
            }],
            Err(_) => Vec::new(),
        },
        (PROPERTIES, "PropertiesChanged") => {
            match body.deserialize::<(String, Properties, Vec<String>)>() {
                Ok((changed, properties, _)) => properties_changed(&object, &changed, &properties),
                Err(_) => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// A service of the speaker came on the bus or left it.
pub fn name_changed(name: &str, here: bool) -> Option<Event> {
    match (name, here) {
        (BLUEZ, true) => Some(Event::BluezHere),
        (BLUEZ, false) => Some(Event::BluezGone),
        (BLUEALSA, true) => Some(Event::BluealsaHere),
        (BLUEALSA, false) => Some(Event::BluealsaGone),
        _ => None,
    }
}

/// The events of a `PropertiesChanged` of `object`.
pub fn properties_changed(object: &str, interface: &str, properties: &Properties) -> Vec<Event> {
    let mut events = Vec::new();
    match interface {
        PCM1 => {
            if let Some(running) = boolean(properties, "Running") {
                events.push(Event::Running {
                    path: object.to_owned(),
                    running,
                });
            }
        }
        ADAPTER1 if object == ADAPTER => {
            if let Some(discoverable) = boolean(properties, "Discoverable") {
                events.push(Event::Discoverable(discoverable));
            }
        }
        DEVICE1 if object.starts_with(ADAPTER) && boolean(properties, "Paired") == Some(true) => {
            events.push(Event::Paired {
                device: object.to_owned(),
            });
        }
        _ => {}
    }
    events
}

/// The rules of the signals followed.
fn rules() -> Result<Vec<MatchRule<'static>>> {
    let signal = || MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let names = |name: &'static str| -> Result<MatchRule<'static>> {
        Ok(signal()
            .sender("org.freedesktop.DBus")?
            .interface("org.freedesktop.DBus")?
            .member("NameOwnerChanged")?
            .arg(0, name)?
            .build())
    };
    Ok(vec![
        names(BLUEZ)?,
        names(BLUEALSA)?,
        signal().sender(BLUEALSA)?.build(),
        signal()
            .sender(BLUEZ)?
            .interface(PROPERTIES)?
            .member("PropertiesChanged")?
            .build(),
    ])
}

/// The system bus, for the speaker (and for the Wi-Fi networks known to
/// the rabbit, masked by `/journal`: `commands::journal`).
#[derive(Clone)]
pub struct Bus {
    connection: Connection,
}

impl Bus {
    pub async fn connect() -> Result<Bus> {
        let connection = timeout(DBUS_WAIT, Connection::system())
            .await
            .map_err(|_| anyhow!("no answer of the system D-Bus"))?
            .context("connecting to the system D-Bus")?;
        Ok(Bus { connection })
    }

    /// The signals of the speaker, in one stream (subscribed before
    /// anything is read: none is missed).
    pub async fn signals(&self) -> Result<SelectAll<MessageStream>> {
        let mut streams = Vec::new();
        for rule in rules()? {
            let stream = timeout(
                DBUS_WAIT,
                MessageStream::for_match_rule(rule, &self.connection, Some(SIGNALS_KEPT)),
            )
            .await
            .map_err(|_| anyhow!("subscribing to the signals: no answer"))?
            .context("subscribing to the signals")?;
            streams.push(stream);
        }
        Ok(futures_util::stream::select_all(streams))
    }

    pub(crate) async fn call<B, R>(
        &self,
        service: &str,
        object: &str,
        interface: &str,
        method: &str,
        body: &B,
    ) -> Result<R>
    where
        B: serde::Serialize + DynamicType,
        R: for<'d> DynamicDeserialize<'d>,
    {
        let reply = timeout(
            DBUS_WAIT,
            self.connection
                .call_method(Some(service), object, Some(interface), method, body),
        )
        .await
        .map_err(|_| anyhow!("{interface}.{method}: no answer"))?
        .with_context(|| format!("{interface}.{method}"))?;
        reply
            .body()
            .deserialize::<R>()
            .with_context(|| format!("reply of {interface}.{method}"))
    }

    async fn set(
        &self,
        service: &str,
        object: &str,
        interface: &str,
        name: &str,
        value: Value<'_>,
    ) -> Result<()> {
        self.call::<_, ()>(
            service,
            object,
            PROPERTIES,
            "Set",
            &(interface, name, value),
        )
        .await
    }

    /// Whether `name` has an owner on the bus now.
    pub async fn present(&self, name: &str) -> bool {
        self.call::<_, bool>(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            &(name,),
        )
        .await
        .unwrap_or(false)
    }

    /// The PCMs of phones BlueALSA has now.
    pub async fn pcms(&self) -> Result<Vec<Event>> {
        let pcms: HashMap<OwnedObjectPath, Properties> = self
            .call(
                BLUEALSA,
                BLUEALSA_MANAGER,
                BLUEALSA_MANAGER1,
                "GetPCMs",
                &(),
            )
            .await?;
        Ok(pcms
            .iter()
            .filter_map(|(path, properties)| {
                Some(Event::Pcm {
                    path: path.as_str().to_owned(),
                    pcm: playable_pcm(properties)?,
                })
            })
            .collect())
    }

    /// The volume of the phone applied by BlueALSA to the samples it gives
    /// (`SoftVolume`): the stream nabd-rs reads is already at the volume
    /// the phone asks, and the mixer of the card stays that of nabz (the
    /// trial: `bluealsa-aplay --volume=software`).
    pub async fn soft_volume(&self, pcm: &str) -> Result<()> {
        self.set(BLUEALSA, pcm, PCM1, "SoftVolume", Value::from(true))
            .await
    }

    /// The agent registered (the default one), the name of the rabbit
    /// given, the window closed: what BlueZ needs once it is there.
    pub async fn set_up(&self, name: &str) -> Result<()> {
        let agent = ObjectPath::try_from(AGENT)?;
        let agents = "/org/bluez";
        // Registered again after a restart of BlueZ: "already exists" is
        // no failure.
        if let Err(error) = self
            .call::<_, ()>(
                BLUEZ,
                agents,
                AGENT_MANAGER1,
                "RegisterAgent",
                &(&agent, CAPABILITY),
            )
            .await
        {
            tracing::debug!("RegisterAgent: {error:#}");
        }
        self.call::<_, ()>(
            BLUEZ,
            agents,
            AGENT_MANAGER1,
            "RequestDefaultAgent",
            &(&agent,),
        )
        .await?;
        self.set_name(name).await
    }

    /// The name the phones see (Alias of the adapter).
    pub async fn set_name(&self, name: &str) -> Result<()> {
        self.set(BLUEZ, ADAPTER, ADAPTER1, "Alias", Value::from(name))
            .await
    }

    /// Neither discoverable nor pairable (both tried, whatever the first
    /// answers).
    pub async fn close_pairing(&self) -> Result<()> {
        let hidden = self
            .set(BLUEZ, ADAPTER, ADAPTER1, "Discoverable", Value::from(false))
            .await;
        let closed = self
            .set(BLUEZ, ADAPTER, ADAPTER1, "Pairable", Value::from(false))
            .await;
        hidden.and(closed)
    }

    /// The phone at `device` trusted: it connects again without the agent.
    pub async fn trust(&self, device: &str) -> Result<()> {
        self.set(BLUEZ, device, DEVICE1, "Trusted", Value::from(true))
            .await
    }

    /// The phone at `device` paused (AVRCP): its player if BlueZ has one,
    /// else the older MediaControl1.
    pub async fn pause(&self, device: &str) -> Result<()> {
        let player: Result<OwnedValue> = self
            .call(
                BLUEZ,
                device,
                PROPERTIES,
                "Get",
                &(MEDIA_CONTROL1, "Player"),
            )
            .await;
        if let Ok(player) = player
            && let Value::ObjectPath(player) = inner(&player)
        {
            return self
                .call::<_, ()>(BLUEZ, player.as_str(), MEDIA_PLAYER1, "Pause", &())
                .await;
        }
        self.call::<_, ()>(BLUEZ, device, MEDIA_CONTROL1, "Pause", &())
            .await
    }

    /// Whether a phone may pair now (the agent asks).
    pub async fn pairing_allowed(&self) -> Result<bool> {
        let objects: HashMap<OwnedObjectPath, HashMap<String, Properties>> = self
            .call(BLUEZ, "/", OBJECT_MANAGER, "GetManagedObjects", &())
            .await?;
        let adapter = objects
            .iter()
            .find(|(path, _)| path.as_str() == ADAPTER)
            .and_then(|(_, interfaces)| interfaces.get(ADAPTER1));
        let flag = |name: &str| adapter.and_then(|a| boolean(a, name)).unwrap_or(false);
        Ok(pairing_allowed(
            flag("Pairable"),
            flag("Discoverable"),
            paired(&objects),
        ))
    }

    /// Whether the phone at `device` is paired (a service it asks).
    pub async fn is_paired(&self, device: &str) -> bool {
        let paired: Result<OwnedValue> = self
            .call(BLUEZ, device, PROPERTIES, "Get", &(DEVICE1, "Paired"))
            .await;
        matches!(paired.as_deref().map(inner), Ok(Value::Bool(true)))
    }

    /// The agent served at [`AGENT`].
    pub async fn serve_agent(&self) -> Result<()> {
        let agent = Agent { bus: self.clone() };
        self.connection
            .object_server()
            .at(AGENT, agent)
            .await
            .context("the pairing agent")?;
        Ok(())
    }
}

/// The phones paired, among the objects of BlueZ (those of the adapter).
pub fn paired(objects: &HashMap<OwnedObjectPath, HashMap<String, Properties>>) -> usize {
    objects
        .iter()
        .filter(|(path, interfaces)| {
            path.as_str().starts_with(&format!("{ADAPTER}/"))
                && interfaces
                    .get(DEVICE1)
                    .and_then(|device| boolean(device, "Paired"))
                    == Some(true)
        })
        .count()
}

/// The pairing agent (org.bluez.Agent1), « Just Works »: a pairing is
/// accepted only while the window is open (the adapter pairable and
/// discoverable) and fewer
/// than four phones are paired; a service only for a phone paired. No code
/// is ever asked nor shown.
struct Agent {
    bus: Bus,
}

/// The answer that refuses (BlueZ then refuses the pairing).
fn rejected() -> zbus::fdo::Error {
    zbus::fdo::Error::AccessDenied("org.bluez.Error.Rejected".to_owned())
}

impl Agent {
    async fn pairing(&self) -> zbus::fdo::Result<()> {
        match self.bus.pairing_allowed().await {
            Ok(true) => Ok(()),
            Ok(false) => {
                tracing::info!("speaker: a pairing refused (window closed, or four phones)");
                Err(rejected())
            }
            Err(error) => {
                tracing::warn!("speaker: pairing refused: {error:#}");
                Err(rejected())
            }
        }
    }
}

#[zbus::interface(name = "org.bluez.Agent1")]
impl Agent {
    async fn release(&self) {}

    async fn request_pin_code(&self, _device: OwnedObjectPath) -> zbus::fdo::Result<String> {
        Err(rejected())
    }

    async fn display_pin_code(
        &self,
        _device: OwnedObjectPath,
        _pincode: String,
    ) -> zbus::fdo::Result<()> {
        Err(rejected())
    }

    async fn request_passkey(&self, _device: OwnedObjectPath) -> zbus::fdo::Result<u32> {
        Err(rejected())
    }

    async fn display_passkey(&self, _device: OwnedObjectPath, _passkey: u32, _entered: u16) {}

    async fn request_confirmation(
        &self,
        _device: OwnedObjectPath,
        _passkey: u32,
    ) -> zbus::fdo::Result<()> {
        self.pairing().await
    }

    async fn request_authorization(&self, _device: OwnedObjectPath) -> zbus::fdo::Result<()> {
        self.pairing().await
    }

    async fn authorize_service(
        &self,
        device: OwnedObjectPath,
        _uuid: String,
    ) -> zbus::fdo::Result<()> {
        if self.bus.is_paired(device.as_str()).await {
            Ok(())
        } else {
            Err(rejected())
        }
    }

    async fn cancel(&self) {}
}

/// Empties a stream of signals into events (for the loop of the service).
pub async fn next_events(signals: &mut SelectAll<MessageStream>) -> Option<Vec<Event>> {
    match signals.next().await? {
        Ok(message) => Some(events_of(&message)),
        Err(error) => {
            tracing::debug!("speaker: signal: {error:#}");
            Some(Vec::new())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(value: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(value).unwrap_or_else(|_| OwnedValue::from(0u8))
    }

    /// The properties of a PCM of BlueALSA 4.3 for a phone that plays.
    fn phone() -> Properties {
        let device = ObjectPath::try_from("/org/bluez/hci0/dev_00_00_5E_00_53_01")
            .unwrap_or_else(|_| ObjectPath::from_static_str_unchecked("/"));
        [
            ("Device", owned(Value::from(device))),
            ("Transport", owned(Value::from("A2DP-sink"))),
            ("Mode", owned(Value::from("source"))),
            ("Running", owned(Value::from(true))),
            ("Format", owned(Value::from(S16_LE))),
            ("Channels", owned(Value::from(2u8))),
            ("Sampling", owned(Value::from(44_100u32))),
            ("Codec", owned(Value::from("SBC"))),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
    }

    #[test]
    fn pcm_d_un_telephone() {
        assert_eq!(
            playable_pcm(&phone()),
            Some(Pcm {
                device: "/org/bluez/hci0/dev_00_00_5E_00_53_01".to_owned(),
                running: true,
                rate: 44_100,
                channels: 2,
            })
        );
        // Rate (BlueALSA after 4.0) rather than Sampling.
        let mut rate = phone();
        rate.remove("Sampling");
        rate.insert("Rate".to_owned(), owned(Value::from(48_000u32)));
        assert_eq!(playable_pcm(&rate).map(|pcm| pcm.rate), Some(48_000));
        // Running missing: not running.
        let mut quiet = phone();
        quiet.remove("Running");
        assert_eq!(playable_pcm(&quiet).map(|pcm| pcm.running), Some(false));
        for (key, value) in [
            ("Mode", owned(Value::from("sink"))),
            ("Transport", owned(Value::from("HFP-AG"))),
            ("Format", owned(Value::from(0x8418u16))),
            ("Channels", owned(Value::from(6u8))),
            ("Sampling", owned(Value::from(22_050u32))),
            ("Mode", owned(Value::from(1u8))),
        ] {
            let mut other = phone();
            other.insert(key.to_owned(), value);
            assert_eq!(playable_pcm(&other), None, "{key}");
        }
        let mut missing = phone();
        missing.remove("Format");
        assert_eq!(playable_pcm(&missing), None);
    }

    #[test]
    fn signaux() {
        let running: Properties = [("Running".to_owned(), owned(Value::from(false)))].into();
        let pcm = "/org/bluealsa/hci0/dev_00_00_5E_00_53_01/a2dpsnk/source";
        assert_eq!(
            properties_changed(pcm, PCM1, &running),
            [Event::Running {
                path: pcm.to_owned(),
                running: false
            }]
        );
        let volume: Properties = [("Volume".to_owned(), owned(Value::from(3u16)))].into();
        assert_eq!(properties_changed(pcm, PCM1, &volume), []);
        let discoverable: Properties =
            [("Discoverable".to_owned(), owned(Value::from(true)))].into();
        assert_eq!(
            properties_changed(ADAPTER, ADAPTER1, &discoverable),
            [Event::Discoverable(true)]
        );
        assert_eq!(
            properties_changed("/org/bluez/hci1", ADAPTER1, &discoverable),
            []
        );
        let device = "/org/bluez/hci0/dev_00_00_5E_00_53_01";
        let paired: Properties = [("Paired".to_owned(), owned(Value::from(true)))].into();
        assert_eq!(
            properties_changed(device, DEVICE1, &paired),
            [Event::Paired {
                device: device.to_owned()
            }]
        );
        let unpaired: Properties = [("Paired".to_owned(), owned(Value::from(false)))].into();
        assert_eq!(properties_changed(device, DEVICE1, &unpaired), []);
        assert_eq!(name_changed(BLUEZ, true), Some(Event::BluezHere));
        assert_eq!(name_changed(BLUEZ, false), Some(Event::BluezGone));
        assert_eq!(name_changed(BLUEALSA, false), Some(Event::BluealsaGone));
        assert_eq!(name_changed(BLUEALSA, true), Some(Event::BluealsaHere));
        assert_eq!(name_changed("org.freedesktop.NetworkManager", true), None);
    }

    #[test]
    fn telephones_appaires() -> Result<()> {
        let device = |paired: bool| -> HashMap<String, Properties> {
            [(
                DEVICE1.to_owned(),
                [("Paired".to_owned(), owned(Value::from(paired)))].into(),
            )]
            .into()
        };
        let path = |text: &str| OwnedObjectPath::try_from(text.to_owned());
        let objects: HashMap<OwnedObjectPath, HashMap<String, Properties>> = [
            (path("/org/bluez/hci0/dev_00_00_5E_00_53_01")?, device(true)),
            (path("/org/bluez/hci0/dev_00_00_5E_00_53_02")?, device(true)),
            (
                path("/org/bluez/hci0/dev_00_00_5E_00_53_03")?,
                device(false),
            ),
            (path("/org/bluez/hci1/dev_00_00_5E_00_53_04")?, device(true)),
            (path(ADAPTER)?, HashMap::new()),
        ]
        .into();
        assert_eq!(paired(&objects), 2);
        Ok(())
    }
}
