//! The third-party applications ("applis", docs/applications-tierces.md):
//! programs installed apart from nabz, which nabweb-rs shows on the
//! Services page (`pages/applis.rs`) and whose web pages it protects with
//! its password (route `/session`, asked by nginx). Not to be confused
//! with the applications of the NFC tags (`nabtags`).
//!
//! Two kinds ([`Kind`]): a *page* (a web page, its program started by its
//! socket at the first request), and a *service* (a program that runs all
//! the time, with a web page or not).
//!
//! Only the applications delivered with nabz may have a web page: it is
//! served on the origin of the interface (`/applis/<name>/`), where its
//! scripts could read the pages of the interface (CSRF tokens, secrets of
//! the services) and act with the session. One installed from an address
//! is a service without web page ([`Manifest::check_external`]).
//!
//! Each one has a folder `<name>/` with its manifest `manifeste.json`
//! ([`Manifest`]) and its program `nabz-<name>`: in `/opt/nabz/applis`
//! for those delivered with nabz ([`Origin::Nabz`]), in `/opt/nabz-applis`
//! for those installed from an address in the interface
//! ([`Origin::External`], `crate::externes`). Its systemd units are
//! `nabz-appli-<name>.service` and, with a web page,
//! `nabz-appli-<name>.socket` (the socket `/run/nabz-appli-<name>.sock`,
//! which nginx serves under `/applis/<name>/`). The folder name is the
//! identity of the application. A folder or a manifest that is a symbolic
//! link is refused, here as by the tool `nabweb-appli` (sudo).

use std::path::Path;

use serde::Deserialize;

/// Name of the manifest in the folder of an application.
pub const MANIFEST: &str = "manifeste.json";
/// The applications delivered with nabz, `<name>/` (those installed from
/// an address: `crate::externes::ExternalPaths`).
pub const NABZ_DIR: &str = nabweb_settings::NABZ_APPLIS_DIR;
/// A larger manifest is refused unread.
pub const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
const MAX_TITLE: usize = 40;
const MAX_DESCRIPTION: usize = 400;
const MAX_VERSION: usize = 20;
const MAX_AUTHOR: usize = 80;
const MAX_HOMEPAGE: usize = 200;

/// The name of an application: `[a-z][a-z0-9-]{0,30}`
/// ([`nabclient::is_appli_name`]). Its folder, its units, the address of
/// its page.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppliName(String);

impl AppliName {
    pub fn parse(name: &str) -> Option<AppliName> {
        nabclient::is_appli_name(name).then(|| AppliName(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The socket unit: the web page of the application.
    pub fn socket_unit(&self) -> String {
        format!("nabz-appli-{}.socket", self.0)
    }

    /// The service unit: its program.
    pub fn service_unit(&self) -> String {
        format!("nabz-appli-{}.service", self.0)
    }

    /// Its program, `nabz-<name>`, in its folder.
    pub fn program(&self) -> String {
        format!("nabz-{}", self.0)
    }
}

impl std::fmt::Display for AppliName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A text in the two languages of the interface.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Texts {
    pub fr: String,
    pub en: String,
}

/// 1 to `max_chars` characters, none of them a control character (no line
/// break) nor an invisible formatting one (Unicode category Cf: zero-width
/// spaces, marks and overrides of the direction of the text…), which could
/// make a text shown look like another one.
fn valid_text(text: &str, max_chars: usize) -> bool {
    let count = text.chars().count();
    count > 0
        && count <= max_chars
        && !text
            .chars()
            .any(|c| c.is_control() || is_format_character(c))
}

/// The characters of the Unicode category Cf (format), Unicode 15.
fn is_format_character(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0001}'
            | '\u{E0020}'..='\u{E007F}'
    )
}

impl Texts {
    fn valid(&self, max_chars: usize) -> bool {
        valid_text(&self.fr, max_chars) && valid_text(&self.en, max_chars)
    }

    pub fn of(&self, lang: crate::i18n::Lang) -> &str {
        match lang {
            crate::i18n::Lang::French => &self.fr,
            crate::i18n::Lang::English => &self.en,
        }
    }
}

/// What an application is (field `type` of the manifest).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A web page: its socket listens, the first request starts the
    /// program, which stops by itself once idle. The kind of the manifests
    /// without `type` (those of before 1.2.0).
    #[default]
    Page,
    /// A program that runs all the time once started, with a web page if
    /// the manifest says `"web": true`.
    Service,
}

/// `manifeste.json`: what the Services page shows of an application. Its
/// name is its folder; its program, `nabz-<name>`, is named by its unit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Page (default) or service.
    #[serde(rename = "type", default)]
    pub kind: Kind,
    /// Name shown, 40 characters at most.
    pub title: Texts,
    /// One or two sentences, 400 characters at most.
    pub description: Texts,
    /// Version of the application (digits, letters, `.`, `+`, `-`).
    pub version: String,
    /// Who wrote it, 80 characters at most (shown as text).
    #[serde(default)]
    pub author: Option<String>,
    /// Address of the project: `https://`, 200 characters at most.
    #[serde(default)]
    pub homepage: Option<String>,
    /// A service with a web page (its socket, as a page). Only for a
    /// service: a page always has one.
    #[serde(default)]
    pub web: bool,
}

impl Manifest {
    /// A manifest, if it is valid.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        let manifest: Manifest = serde_json::from_str(text).map_err(|error| error.to_string())?;
        manifest.check()?;
        Ok(manifest)
    }

    fn check(&self) -> Result<(), String> {
        if !self.title.valid(MAX_TITLE) {
            return Err(format!("title: 1 to {MAX_TITLE} characters"));
        }
        if !self.description.valid(MAX_DESCRIPTION) {
            return Err(format!("description: 1 to {MAX_DESCRIPTION} characters"));
        }
        let version_chars = |byte: u8| byte.is_ascii_alphanumeric() || b".+-".contains(&byte);
        if self.version.is_empty()
            || self.version.len() > MAX_VERSION
            || !self.version.bytes().all(version_chars)
        {
            return Err(format!("version {:?}", self.version));
        }
        if let Some(author) = &self.author
            && !valid_text(author, MAX_AUTHOR)
        {
            return Err(format!("author: 1 to {MAX_AUTHOR} characters"));
        }
        if let Some(homepage) = &self.homepage
            && !valid_homepage(homepage)
        {
            return Err(format!(
                "homepage: https://…, {MAX_HOMEPAGE} characters at most, no space or quote"
            ));
        }
        if self.web && self.kind == Kind::Page {
            return Err("web: only for a service (a page always has one)".to_owned());
        }
        Ok(())
    }

    /// Whether it has a web page (and so a socket unit).
    pub fn has_page(&self) -> bool {
        self.kind == Kind::Page || self.web
    }

    /// An application installed from an address is a service without web
    /// page: its page would be served on the origin of the interface (see
    /// the module).
    pub fn check_external(&self) -> Result<(), &'static str> {
        if self.has_page() {
            Err(
                "a web page: only for the applications delivered with nabz; \
                 one installed from an address is a service without web page",
            )
        } else {
            Ok(())
        }
    }
}

/// An `https://` address of printable ASCII characters, without space,
/// quote, angle bracket or backslash: shown as a link.
fn valid_homepage(address: &str) -> bool {
    address.len() <= MAX_HOMEPAGE
        && address.len() > "https://".len()
        && address.starts_with("https://")
        && address
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"\"'<>\\`".contains(&byte))
}

/// Where an application comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Delivered with nabz (`/opt/nabz/applis`): updated with it.
    Nabz,
    /// Installed from an address in the interface (`/opt/nabz-applis`):
    /// can be uninstalled.
    External,
}

/// An installed application: its name (its folder), its manifest, where
/// it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appli {
    pub name: AppliName,
    pub manifest: Manifest,
    pub origin: Origin,
}

impl Appli {
    /// The unit that the card starts and stops: the socket of a page, the
    /// service of a service.
    pub fn main_unit(&self) -> String {
        match self.manifest.kind {
            Kind::Page => self.name.socket_unit(),
            Kind::Service => self.name.service_unit(),
        }
    }
}

/// The folders of the applications: those delivered with nabz, and those
/// installed from the interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders<'a> {
    pub nabz: &'a Path,
    pub external: &'a Path,
}

impl<'a> Folders<'a> {
    /// The folders of the third-party applications in `settings`.
    pub fn of(settings: &'a nabweb_settings::Settings) -> Folders<'a> {
        Folders {
            nabz: &settings.applis_dir,
            external: &settings.external.applis,
        }
    }
}

/// The kind of a path, without following a symbolic link: `Ok` if
/// `is_kind`.
fn own(path: &Path, is_kind: fn(&std::fs::FileType) -> bool) -> Result<std::fs::Metadata, String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if is_kind(&metadata.file_type()) {
        Ok(metadata)
    } else {
        Err(format!(
            "{}: not a folder or file of its own",
            path.display()
        ))
    }
}

/// The application `name` installed in `directory`: a real folder (not a
/// symbolic link) holding a regular manifest; one installed from an
/// address with a web page is refused ([`Manifest::check_external`]).
pub fn read(directory: &Path, name: &str, origin: Origin) -> Result<Appli, String> {
    let name = AppliName::parse(name).ok_or_else(|| format!("name {name:?}"))?;
    let folder = directory.join(name.as_str());
    let path = folder.join(MANIFEST);
    own(&folder, std::fs::FileType::is_dir)?;
    if own(&path, std::fs::FileType::is_file)?.len() > MAX_MANIFEST_BYTES {
        return Err(format!("{}: too large", path.display()));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let manifest =
        Manifest::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if origin == Origin::External {
        manifest
            .check_external()
            .map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(Appli {
        name,
        manifest,
        origin,
    })
}

/// Whether nabz delivers an application of this name: its folder exists
/// (even invalid). An application installed from the interface cannot
/// take its name.
pub fn delivered_by_nabz(nabz: &Path, name: &AppliName) -> bool {
    std::fs::symlink_metadata(nabz.join(name.as_str())).is_ok()
}

/// The application `name`: delivered with nabz, else installed from the
/// interface.
pub fn find(folders: &Folders<'_>, name: &str) -> Result<Appli, String> {
    match AppliName::parse(name) {
        Some(parsed) if delivered_by_nabz(folders.nabz, &parsed) => {
            read(folders.nabz, name, Origin::Nabz)
        }
        _ => read(folders.external, name, Origin::External),
    }
}

/// The applications installed in `directory`, by name; the invalid ones
/// are logged and left out, the temporary folders of the tool (`.<name>…`)
/// silently. No folder: none.
fn installed_in(directory: &Path, origin: Origin) -> Vec<Appli> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            if name.starts_with('.') {
                return None;
            }
            match read(directory, &name, origin) {
                Ok(appli) => Some(appli),
                Err(error) => {
                    tracing::warn!(error, "third-party application left out");
                    None
                }
            }
        })
        .collect()
}

/// The applications installed, by name: those of nabz, then those of the
/// interface whose name nabz does not use.
pub fn installed(folders: &Folders<'_>) -> Vec<Appli> {
    let mut applis = installed_in(folders.nabz, Origin::Nabz);
    for appli in installed_in(folders.external, Origin::External) {
        if delivered_by_nabz(folders.nabz, &appli.name) {
            tracing::warn!(
                "third-party application {} left out: nabz delivers one of this name",
                appli.name
            );
        } else {
            applis.push(appli);
        }
    }
    applis.sort_by(|a, b| a.name.cmp(&b.name));
    applis
}

/// The applications installed from an address whose update was cut: the
/// previous version kept aside (`.<name>.ancien`, see `crate::appli_tool`)
/// and none in place. The next action of the tool on that name, or the
/// next boot (`appli-tool recover-all`), puts it back.
pub fn incomplete(folders: &Folders<'_>) -> Vec<AppliName> {
    let Ok(entries) = std::fs::read_dir(folders.external) else {
        return Vec::new();
    };
    let mut names: Vec<AppliName> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let name = file_name
                .to_str()?
                .strip_prefix('.')?
                .strip_suffix(".ancien")?;
            let name = AppliName::parse(name)?;
            let folder = folders.external.join(name.as_str());
            (std::fs::symlink_metadata(folder).is_err() && !delivered_by_nabz(folders.nabz, &name))
                .then_some(name)
        })
        .collect();
    names.sort();
    names
}

/// The units of an application, as files: `nabz-appli-<name>.service`,
/// and `nabz-appli-<name>.socket` if it has a web page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Units {
    pub service: String,
    pub socket: Option<String>,
}

/// Lines of every service unit of an application, after `[Service]`
/// (those of the Sudoku, tried on the rabbit: systemd 247, kernel 5.15).
/// The socket of PostgreSQL is out of reach: the rabbit trusts every local
/// connection to it (`local all all trust` in pg_hba.conf). So is that of
/// avahi-daemon (`/run/avahi-daemon/socket`, which libnss-mdns opens as
/// `/var/run/avahi-daemon/socket`): it would tell the names and addresses
/// of the local network. So is the system bus of D-Bus (`/run/dbus`):
/// avahi-daemon, NetworkManager and others answer there. The dynamic user
/// does not need it (systemd resolves it through nss-systemd, by varlink).
/// So is the folder of nabz (`/run/nabz`): the address of the automations,
/// for nginx only (nabz checks the users too: the folder is made again at
/// each start of nabz, which an application started before does not see).
const SANDBOX: &str = "\
DynamicUser=yes
UMask=0077
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
ProtectProc=invisible
ProcSubset=pid
CapabilityBoundingSet=
RestrictNamespaces=yes
RestrictRealtime=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
PrivateUsers=yes
InaccessiblePaths=-/run/postgresql -/var/run/postgresql
InaccessiblePaths=-/run/avahi-daemon -/var/run/avahi-daemon
InaccessiblePaths=-/run/dbus -/var/run/dbus
InaccessiblePaths=-/run/nabz
TimeoutStopSec=10s
";

/// The line of [`SANDBOX`] that hides PostgreSQL: required in every unit
/// of an application ([`check_units`]).
pub const NO_POSTGRESQL: &str = "InaccessiblePaths=-/run/postgresql -/var/run/postgresql";

/// The line of [`SANDBOX`] that hides the socket of avahi-daemon (mDNS):
/// required in every unit of an application ([`check_units`]).
pub const NO_AVAHI: &str = "InaccessiblePaths=-/run/avahi-daemon -/var/run/avahi-daemon";

/// The line of [`SANDBOX`] that hides the system bus of D-Bus: required in
/// every unit of an application ([`check_units`]).
pub const NO_DBUS: &str = "InaccessiblePaths=-/run/dbus -/var/run/dbus";

/// The line of [`SANDBOX`] that hides the folder of nabz (the socket of the
/// automations): required in every unit of an application
/// ([`check_units`]).
pub const NO_NABZ: &str = "InaccessiblePaths=-/run/nabz";

/// The IPv4 ranges of the local network a service may not reach: 10/8,
/// 172.16/12, 192.168/16 (RFC 1918) and the shared space 100.64/10 (RFC
/// 6598, carrier-grade NAT). Built from their bytes: the public export of
/// the repository refuses these addresses written in full.
const LOCAL_IPV4: [([u8; 4], u8); 4] = [
    ([10, 0, 0, 0], 8),
    ([172, 16, 0, 0], 12),
    ([192, 168, 0, 0], 16),
    ([100, 64, 0, 0], 10),
];

/// `IPAddressDeny=` of a service: the rabbit itself (`localhost`: every
/// local port, SSH, nginx, PostgreSQL in TCP; it reaches nabd on its Unix
/// socket, `nabclient::APPLIS_SOCKET`), the local network (IPv4 above,
/// unique local IPv6 fc00::/7), the link-local addresses (169.254/16,
/// fe80::/10) and multicast; the Internet stays open.
pub fn local_network_denied() -> String {
    let ipv4: Vec<String> = LOCAL_IPV4
        .iter()
        .map(|(address, prefix)| format!("{}/{prefix}", std::net::Ipv4Addr::from(*address)))
        .collect();
    format!(
        "IPAddressDeny=localhost {} fc00::/7 link-local multicast",
        ipv4.join(" ")
    )
}

/// `RestrictAddressFamilies=` of a service: no IPv6, whose global
/// addresses (those of the rabbit and of the local network included) no
/// range can deny; the Internet is reached in IPv4.
pub const SERVICE_FAMILIES: &str = "RestrictAddressFamilies=AF_UNIX AF_INET";

/// The line of a service that mounts the `resolv.conf` of nabz read-only
/// as its `/etc/resolv.conf`: required ([`check_units`]). The package
/// installs it in `/opt/nabz/share/applis` (`nabweb-rs/applis-resolv.conf`
/// in the repository): fixed public resolvers in IPv4, since the rabbit's
/// own DNS server (the router, or a local resolver) is on the local network
/// or the loopback, both closed to a service. Without the `-` prefix: a
/// missing file stops the service from starting instead of leaving it the
/// rabbit's resolver, which it cannot reach.
pub const SERVICE_RESOLVER: &str =
    "BindReadOnlyPaths=/opt/nabz/share/applis/resolv.conf:/etc/resolv.conf";

/// The units of an application, as written by nabz, in the form the
/// public repository can hold (`exemples/clignote/unites/`): the IPv4
/// ranges of [`local_network_denied`] without their final zero bytes
/// (`192.168/16`). `paquet/test-systemd.sh` writes them in full again
/// before giving the unit to systemd. Tests only (`unites_de_l_exemple`).
#[cfg(test)]
pub fn public_form(unit: &str) -> String {
    let full = local_network_denied();
    let short = LOCAL_IPV4
        .iter()
        .fold(full.clone(), |line, (address, prefix)| {
            let written = format!("{}/{prefix}", std::net::Ipv4Addr::from(*address));
            let significant = address
                .iter()
                .rposition(|byte| *byte != 0)
                .map_or(1, |last| last + 1);
            let shortened: Vec<String> = address[..significant].iter().map(u8::to_string).collect();
            line.replace(&written, &format!("{}/{prefix}", shortened.join(".")))
        });
    unit.replace(&full, &short)
}

/// The service unit that nabz writes for an application installed from
/// the interface (`crate::appli_tool`), from its name only: nothing of the
/// archive goes into it (the author chooses neither the user nor the
/// sandbox), and it never has a socket (no web page: see the module).
/// `folder` is where the applications of the interface are installed
/// (`/opt/nabz-applis`).
pub fn external_unit(folder: &Path, name: &AppliName) -> String {
    let program = folder.join(name.as_str()).join(name.program());
    format!(
        "# Written by nabz (nabweb-appli install) for {folder}/{name}: not to be edited,\n\
         # replaced when the application is installed again, removed when it is uninstalled\n\
         # (docs/applications-tierces.md).\n\
         [Unit]\n\
         Description=Nabaztag third-party service {name}\n\
         Wants=network-online.target\n\
         After=network-online.target nabd-rs.service\n\
         # Restarted after a failure, five times in five minutes at most.\n\
         StartLimitIntervalSec=300\n\
         StartLimitBurst=5\n\
         \n\
         [Service]\n\
         Type=simple\n\
         ExecStart={program}\n\
         Restart=on-failure\n\
         RestartSec=10\n\
         StateDirectory=nabz-appli-{name}\n\
         {SANDBOX}\
         # IP: the Internet in IPv4 only; neither the rabbit itself (nabd: its Unix\n\
         # socket, /run/nabd-applis.sock) nor the local network.\n\
         {SERVICE_FAMILIES}\n\
         {denied}\n\
         # DNS: fixed public resolvers (the rabbit's own are on the local network or\n\
         # the loopback).\n\
         {SERVICE_RESOLVER}\n\
         MemoryMax=64M\n\
         TasksMax=16\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n",
        folder = folder.display(),
        program = program.display(),
        denied = local_network_denied(),
    )
}

/// The kind as the units, the tool and `verify-appli` write it.
pub fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Page => "page",
        Kind::Service => "service",
    }
}

/// Whether the units of an application follow the contract
/// (docs/applications-tierces.md): the sandbox, the state folder, the
/// program, the socket of its web page, and what its kind asks. Checked
/// for the applications of this repository (tests) and for the units nabz
/// writes. `program` is the path of its program.
pub fn check_units(
    name: &AppliName,
    manifest: &Manifest,
    program: &str,
    units: &Units,
) -> Result<(), String> {
    let service = &units.service;
    let has = |unit: &str, line: &str| unit.lines().any(|l| l == line);
    let missing = |unit: &str, line: &str| -> Result<(), String> {
        if has(unit, line) {
            Ok(())
        } else {
            Err(format!("{name}: missing {line:?}"))
        }
    };
    let exec = service.lines().any(|line| {
        line.strip_prefix("ExecStart=").is_some_and(|command| {
            command == program || command.starts_with(&format!("{program} "))
        })
    });
    if !exec {
        return Err(format!("{name}: ExecStart={program}"));
    }
    let state = format!("StateDirectory=nabz-appli-{name}");
    let socket_unit = name.socket_unit();
    let requires = format!("Requires={socket_unit}");
    for line in [
        "DynamicUser=yes",
        state.as_str(),
        "NoNewPrivileges=yes",
        "ProtectSystem=strict",
        "PrivateDevices=yes",
        "CapabilityBoundingSet=",
        "ProtectProc=invisible",
        "ProcSubset=pid",
        "SystemCallFilter=@system-service",
        "PrivateUsers=yes",
        NO_POSTGRESQL,
        NO_AVAHI,
        NO_DBUS,
        NO_NABZ,
    ] {
        missing(service, line)?;
    }
    for prefix in ["MemoryMax=", "TimeoutStopSec="] {
        if !service.lines().any(|line| line.starts_with(prefix)) {
            return Err(format!("{name}: {prefix}"));
        }
    }
    for forbidden in [
        "User=",
        "Group=",
        "AmbientCapabilities=",
        "SupplementaryGroups=",
        "IPAddressAllow=any",
    ] {
        if service.lines().any(|line| line.starts_with(forbidden)) {
            return Err(format!("{name}: {forbidden} not allowed"));
        }
    }
    match manifest.kind {
        Kind::Page => {
            for line in [
                requires.as_str(),
                // The socket starts it again: no restart loop.
                "Restart=no",
                "RestrictAddressFamilies=AF_UNIX AF_INET",
                "IPAddressAllow=localhost",
                "IPAddressDeny=any",
            ] {
                missing(service, line)?;
            }
            if has(service, "[Install]") {
                return Err(format!(
                    "{name}: a page has no [Install], its socket starts it"
                ));
            }
        }
        Kind::Service => {
            for line in [
                "Restart=on-failure",
                SERVICE_FAMILIES,
                local_network_denied().as_str(),
                SERVICE_RESOLVER,
                "[Install]",
                "WantedBy=multi-user.target",
            ] {
                missing(service, line)?;
            }
            if !service
                .lines()
                .any(|line| line.starts_with("StartLimitBurst="))
            {
                return Err(format!("{name}: StartLimitBurst"));
            }
            // systemd adds up the lines: a second one could add IPv6.
            let families = service
                .lines()
                .filter(|line| line.starts_with("RestrictAddressFamilies="))
                .count();
            if families != 1 {
                return Err(format!("{name}: one {SERVICE_FAMILIES} line, nothing more"));
            }
            // Another mount could hide the resolvers of nabz, or open a path.
            let binds = service
                .lines()
                .filter(|line| {
                    line.starts_with("BindPaths=") || line.starts_with("BindReadOnlyPaths=")
                })
                .count();
            if binds != 1 {
                return Err(format!(
                    "{name}: one {SERVICE_RESOLVER} line, no other mount"
                ));
            }
            // An allowed address wins over the denied ones (the loopback).
            if service
                .lines()
                .any(|line| line.starts_with("IPAddressAllow="))
            {
                return Err(format!("{name}: IPAddressAllow= not allowed for a service"));
            }
            if has(service, &requires) != manifest.web {
                return Err(format!(
                    "{name}: {requires} if and only if it has a web page"
                ));
            }
        }
    }
    match (&units.socket, manifest.has_page()) {
        (Some(socket), true) => {
            for line in [
                format!("ListenStream=/run/nabz-appli-{name}.sock").as_str(),
                "SocketUser=www-data",
                "SocketGroup=www-data",
                "SocketMode=0600",
                "[Install]",
                "WantedBy=sockets.target",
            ] {
                missing(socket, line)?;
            }
            Ok(())
        }
        (None, false) => Ok(()),
        (None, true) => Err(format!("{name}: its web page needs {socket_unit}")),
        (Some(_), false) => Err(format!("{name}: {socket_unit} without a web page")),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const SUDOKU: &str = r#"{
        "title": {"fr": "Sudoku", "en": "Sudoku"},
        "description": {"fr": "Une grille.", "en": "A grid."},
        "version": "0.1.4"
    }"#;

    /// A service, as Mireille would publish one.
    pub const SERVICE: &str = r#"{
        "type": "service",
        "title": {"fr": "Potager", "en": "Garden"},
        "description": {"fr": "Relie le lapin au Potager.", "en": "Links the rabbit to the Garden."},
        "version": "2.1.0",
        "author": "Mireille Lapin",
        "homepage": "https://potager.example/lapin"
    }"#;

    fn name(text: &str) -> anyhow::Result<AppliName> {
        AppliName::parse(text).ok_or_else(|| anyhow::anyhow!("name {text}"))
    }

    #[test]
    fn noms() -> anyhow::Result<()> {
        for name in [
            "a",
            "sudoku",
            "jeu-2",
            "a0",
            &format!("a{}", "b".repeat(30)),
        ] {
            assert!(AppliName::parse(name).is_some(), "{name}");
        }
        for name in [
            "",
            "Sudoku",
            "2048",
            "-jeu",
            "jeu_2",
            "jeu 2",
            "../etc",
            "é",
            "jeu\n",
            ".sudoku",
            &format!("a{}", "b".repeat(31)),
        ] {
            assert!(AppliName::parse(name).is_none(), "{name:?}");
        }
        let sudoku = name("sudoku")?;
        assert_eq!(sudoku.socket_unit(), "nabz-appli-sudoku.socket");
        assert_eq!(sudoku.service_unit(), "nabz-appli-sudoku.service");
        assert_eq!(sudoku.program(), "nabz-sudoku");
        Ok(())
    }

    #[test]
    fn manifestes() -> anyhow::Result<()> {
        let manifest = Manifest::parse(SUDOKU).map_err(anyhow::Error::msg)?;
        assert_eq!(manifest.title.of(crate::i18n::Lang::French), "Sudoku");
        assert_eq!(
            manifest.description.of(crate::i18n::Lang::English),
            "A grid."
        );
        // Without type: a page, as before 1.2.0.
        assert_eq!(manifest.kind, Kind::Page);
        assert!(manifest.has_page());
        assert_eq!((manifest.author, manifest.homepage), (None, None));
        let changed = |from: &str, to: &str| Manifest::parse(&SUDOKU.replace(from, to));
        for (from, to) in [
            (r#""fr": "Sudoku""#, r#""fr": """#),
            (r#""en": "A grid.""#, r#""en": "A\ngrid.""#),
            (
                r#""fr": "Sudoku""#,
                &format!(r#""fr": "{}""#, "x".repeat(41)),
            ),
            (r#""0.1.4""#, r#""""#),
            (r#""0.1.4""#, r#""0.1 4""#),
            (r#""0.1.4""#, &format!(r#""{}""#, "1".repeat(21))),
            // The fields of before 1.0.0 are refused: the folder is the
            // name, the unit names the program.
            (r#""version""#, r#""name": "sudoku", "version""#),
            (r#""version""#, r#""binary": "nabz-sudoku", "version""#),
            (r#", "en": "Sudoku""#, ""),
            // A page always has its web page; an unknown kind.
            (r#""version""#, r#""web": true, "version""#),
            (r#""version""#, r#""type": "daemon", "version""#),
            (r#""version""#, r#""type": "Service", "version""#),
        ] {
            assert!(changed(from, to).is_err(), "{to}");
        }
        assert!(Manifest::parse("not json").is_err());
        Ok(())
    }

    #[test]
    fn manifestes_de_service() -> anyhow::Result<()> {
        let service = Manifest::parse(SERVICE).map_err(anyhow::Error::msg)?;
        assert_eq!(service.kind, Kind::Service);
        assert!(!service.has_page());
        assert_eq!(service.author.as_deref(), Some("Mireille Lapin"));
        let with_page =
            Manifest::parse(&SERVICE.replace(r#""version""#, r#""web": true, "version""#))
                .map_err(anyhow::Error::msg)?;
        assert!(with_page.has_page());
        let changed = |from: &str, to: &str| Manifest::parse(&SERVICE.replace(from, to));
        for (from, to) in [
            ("Mireille Lapin", ""),
            ("Mireille Lapin", &"c".repeat(81)),
            ("Mireille Lapin", "Mireille\tLapin"),
            (
                "https://potager.example/lapin",
                "http://potager.example/lapin",
            ),
            ("https://potager.example/lapin", "https://"),
            (
                "https://potager.example/lapin",
                "https://potager.example/a b",
            ),
            (
                "https://potager.example/lapin",
                "https://potager.example/\\\"><script>",
            ),
            ("https://potager.example/lapin", "javascript:alert(1)"),
            (
                "https://potager.example/lapin",
                &format!("https://potager.example/{}", "a".repeat(180)),
            ),
        ] {
            assert!(changed(from, to).is_err(), "{to}");
        }
        assert!(changed("Mireille Lapin", &"c".repeat(80)).is_ok());
        // Invisible formatting characters: refused in every text shown.
        for invisible in [
            '\u{200B}',
            '\u{200F}',
            '\u{202A}',
            '\u{202E}',
            '\u{2066}',
            '\u{2069}',
            '\u{FEFF}',
            '\u{00AD}',
            '\u{E0041}',
        ] {
            let text = format!("Mireille{invisible}Lapin");
            assert!(changed("Mireille Lapin", &text).is_err(), "{invisible:?}");
            assert!(
                changed("\"Potager\"", &format!("\"{text}\"")).is_err(),
                "{invisible:?}"
            );
        }
        assert!(changed("Mireille Lapin", "Mireille Lapin ⏻ é 漢").is_ok());
        Ok(())
    }

    #[test]
    fn applis_installees() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let nabz = directory.path().join("nabz");
        let external = directory.path().join("externes");
        let folders = Folders {
            nabz: &nabz,
            external: &external,
        };
        assert!(installed(&folders).is_empty());
        let install = |folder: &Path, name: &str, text: &str| -> anyhow::Result<()> {
            std::fs::create_dir_all(folder.join(name))?;
            std::fs::write(folder.join(name).join(MANIFEST), text)?;
            Ok(())
        };
        install(&nabz, "sudoku", SUDOKU)?;
        install(&nabz, "echecs", SUDOKU)?;
        // Invalid folder name, invalid manifest, no manifest, too large:
        // left out.
        install(&nabz, "Majuscule", SUDOKU)?;
        install(&nabz, "invalide", "{}")?;
        std::fs::create_dir(nabz.join("vide"))?;
        install(
            &nabz,
            "grand",
            &SUDOKU.replace("A grid.", &" ".repeat(20_000)),
        )?;
        std::fs::write(nabz.join("fichier"), "")?;
        // Symbolic links: a folder, a manifest, both refused.
        std::os::unix::fs::symlink(nabz.join("sudoku"), nabz.join("lien"))?;
        std::fs::create_dir(nabz.join("manifeste-lie"))?;
        std::os::unix::fs::symlink(
            nabz.join("sudoku").join(MANIFEST),
            nabz.join("manifeste-lie").join(MANIFEST),
        )?;
        // Installed from the interface: a service, a temporary folder of
        // the tool, and a name that nabz delivers (left out).
        install(&external, "potager", SERVICE)?;
        install(&external, ".potager.nouveau", SERVICE)?;
        install(&external, "sudoku", SERVICE)?;
        let names: Vec<(String, Origin)> = installed(&folders)
            .into_iter()
            .map(|appli| (appli.name.to_string(), appli.origin))
            .collect();
        assert_eq!(
            names,
            [
                ("echecs".to_owned(), Origin::Nabz),
                ("potager".to_owned(), Origin::External),
                ("sudoku".to_owned(), Origin::Nabz)
            ]
        );
        for refused in ["lien", "manifeste-lie", "../sudoku", "vide"] {
            assert!(read(&nabz, refused, Origin::Nabz).is_err(), "{refused}");
        }
        assert_eq!(find(&folders, "sudoku").map(|a| a.origin), Ok(Origin::Nabz));
        let potager = find(&folders, "potager").map_err(anyhow::Error::msg)?;
        assert_eq!(potager.origin, Origin::External);
        assert_eq!(potager.main_unit(), "nabz-appli-potager.service");
        assert!(find(&folders, ".potager.nouveau").is_err());
        assert!(find(&folders, "absente").is_err());
        assert!(delivered_by_nabz(&nabz, &name("invalide")?));
        // Installed from an address with a web page (a page, or a service
        // with "web": true): refused, no card; delivered with nabz: fine.
        install(&external, "page", SUDOKU)?;
        install(
            &external,
            "service-web",
            &SERVICE.replace(r#""version""#, r#""web": true, "version""#),
        )?;
        for refused in ["page", "service-web"] {
            let error = read(&external, refused, Origin::External).err();
            assert!(
                error
                    .as_deref()
                    .is_some_and(|error| error.contains("a web page")),
                "{error:?}"
            );
            assert!(find(&folders, refused).is_err());
        }
        assert!(read(&external, "page", Origin::Nabz).is_ok());
        assert_eq!(installed(&folders).len(), 3);
        // An update cut: the previous version aside, none in place.
        assert!(incomplete(&folders).is_empty());
        std::fs::create_dir_all(external.join(".coupee.ancien"))?;
        std::fs::create_dir_all(external.join(".potager.ancien"))?;
        assert_eq!(incomplete(&folders), [name("coupee")?]);
        assert!(!delivered_by_nabz(&nabz, &name("potager")?));
        Ok(())
    }

    /// The unit written for an application of the interface follows the
    /// contract; nothing of its manifest goes into it, and it has no
    /// socket.
    #[test]
    fn unite_ecrite_par_nabz() -> anyhow::Result<()> {
        let folder = Path::new("/opt/nabz-applis");
        let potager = name("potager")?;
        let program = "/opt/nabz-applis/potager/nabz-potager";
        let service = Manifest::parse(SERVICE).map_err(anyhow::Error::msg)?;
        let written = external_unit(folder, &potager);
        let units = Units {
            service: written.clone(),
            socket: None,
        };
        check_units(&potager, &service, program, &units).map_err(anyhow::Error::msg)?;
        for text in [
            "Mireille", "Potager", "Garden", "2.1.0", "https://", ".socket",
        ] {
            assert!(!written.contains(text), "{text} in\n{written}");
        }
        assert!(written.contains("\nExecStart=/opt/nabz-applis/potager/nabz-potager\n"));
        assert_eq!(written.matches("Wants=network-online.target").count(), 1);
        assert!(!written.contains("Requires="));
        // The checks see a change of the sandbox.
        for (from, to) in [
            ("DynamicUser=yes", "User=root"),
            ("ProtectSystem=strict", "ProtectSystem=full"),
            ("MemoryMax=64M", ""),
            ("TimeoutStopSec=10s", ""),
            (NO_POSTGRESQL, ""),
            (NO_AVAHI, ""),
            (NO_DBUS, ""),
            (NO_NABZ, ""),
            (NO_NABZ, "InaccessiblePaths=-/run/nabz/automatisations.sock"),
            (NO_DBUS, "InaccessiblePaths=-/run/dbus/system_bus_socket"),
            (NO_AVAHI, "InaccessiblePaths=-/run/avahi-daemon"),
            (NO_AVAHI, "InaccessiblePaths=-/var/run/avahi-daemon/socket"),
            (
                "InaccessiblePaths=-/run/postgresql",
                "InaccessiblePaths=-/tmp",
            ),
            (
                local_network_denied().as_str(),
                "IPAddressDeny=link-local multicast",
            ),
            (
                SERVICE_FAMILIES,
                "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
            ),
            (SERVICE_RESOLVER, ""),
            (
                SERVICE_RESOLVER,
                "BindReadOnlyPaths=/opt/nabz-applis/potager/resolv.conf:/etc/resolv.conf",
            ),
            (
                SERVICE_RESOLVER,
                "BindReadOnlyPaths=-/opt/nabz/share/applis/resolv.conf:/etc/resolv.conf",
            ),
            ("Restart=on-failure", "Restart=always"),
            ("[Install]", ""),
            (
                "ExecStart=/opt/nabz-applis/potager/nabz-potager",
                "ExecStart=/bin/sh",
            ),
        ] {
            let changed = Units {
                service: written.replace(from, to),
                socket: None,
            };
            assert!(
                check_units(&potager, &service, program, &changed).is_err(),
                "{to}"
            );
        }
        for added in [
            "AmbientCapabilities=CAP_NET_ADMIN",
            "IPAddressAllow=any",
            "IPAddressAllow=localhost",
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
            "BindReadOnlyPaths=/opt/nabz-applis/potager/resolv.conf:/etc/resolv.conf",
            "BindPaths=/run/postgresql",
            SERVICE_RESOLVER,
        ] {
            let changed = Units {
                service: format!("{written}{added}\n"),
                socket: None,
            };
            assert!(
                check_units(&potager, &service, program, &changed).is_err(),
                "{added}"
            );
        }
        // A socket for a service without web page: refused.
        let with_socket = Units {
            service: written,
            socket: Some("[Socket]\n".to_owned()),
        };
        assert!(check_units(&potager, &service, program, &with_socket).is_err());
        Ok(())
    }

    /// The checks of the units of a page (the Sudoku of this repository):
    /// no restart loop (its socket starts it again), a socket required.
    #[test]
    fn unites_d_une_page() -> anyhow::Result<()> {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../applis/sudoku");
        let sudoku = name("sudoku")?;
        let manifest = Manifest::parse(&std::fs::read_to_string(folder.join(MANIFEST))?)
            .map_err(anyhow::Error::msg)?;
        let units = Units {
            service: std::fs::read_to_string(folder.join(sudoku.service_unit()))?,
            socket: Some(std::fs::read_to_string(folder.join(sudoku.socket_unit()))?),
        };
        let program = "/opt/nabz/applis/sudoku/nabz-sudoku";
        check_units(&sudoku, &manifest, program, &units).map_err(anyhow::Error::msg)?;
        let looping = Units {
            service: units.service.replace("Restart=no", "Restart=on-failure"),
            ..units.clone()
        };
        assert!(check_units(&sudoku, &manifest, program, &looping).is_err());
        // Neither the socket of PostgreSQL, nor that of avahi-daemon, nor
        // the system bus, nor the folder of nabz.
        for hidden in [NO_POSTGRESQL, NO_AVAHI, NO_DBUS, NO_NABZ] {
            let open = Units {
                service: units.service.replace(hidden, ""),
                ..units.clone()
            };
            assert!(
                check_units(&sudoku, &manifest, program, &open).is_err(),
                "{hidden}"
            );
        }
        let without_socket = Units {
            socket: None,
            ..units
        };
        assert!(check_units(&sudoku, &manifest, program, &without_socket).is_err());
        Ok(())
    }

    /// A service may reach neither the rabbit itself nor the local network:
    /// the IPv4 ranges written in full in its unit, shortened in the
    /// public form (which the public export accepts), the loopback denied.
    #[test]
    fn reseau_local_refuse() {
        let denied = local_network_denied();
        let v4 = |a, b| format!("{}/", std::net::Ipv4Addr::new(a, b, 0, 0));
        for (start, prefix) in [
            (v4(10, 0), 8),
            (v4(172, 16), 12),
            (v4(192, 168), 16),
            (v4(100, 64), 10),
        ] {
            assert!(denied.contains(&format!("{start}{prefix} ")), "{denied}");
        }
        for other in [
            "IPAddressDeny=localhost ",
            "fc00::/7",
            "link-local",
            "multicast",
        ] {
            assert!(denied.contains(other), "{denied}");
        }
        assert!(!denied.contains("any"));
        let public = public_form(&format!("x\n{denied}\ny\n"));
        assert_eq!(
            public,
            "x\nIPAddressDeny=localhost 10/8 172.16/12 192.168/16 100.64/10 fc00::/7 link-local multicast\ny\n"
        );
        assert_eq!(public_form("IPAddressDeny=any\n"), "IPAddressDeny=any\n");
    }

    /// The `resolv.conf` of the services (`applis-resolv.conf`, installed
    /// where [`SERVICE_RESOLVER`] takes it): fixed public IPv4 resolvers,
    /// reachable through the sandbox (none in a denied range), three at
    /// most (glibc reads no more), no search domain.
    #[test]
    fn resolveurs_des_services() -> anyhow::Result<()> {
        let text = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("applis-resolv.conf"),
        )?;
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        assert_eq!(
            lines,
            [
                "nameserver 9.9.9.9",
                "nameserver 149.112.112.112",
                "nameserver 1.1.1.1",
                "options timeout:2 attempts:2",
            ]
        );
        let in_range = |address: std::net::Ipv4Addr, (start, prefix): &([u8; 4], u8)| {
            let mask = u32::MAX << (32 - u32::from(*prefix));
            u32::from(address) & mask == u32::from_be_bytes(*start)
        };
        for line in &lines {
            let Some(server) = line.strip_prefix("nameserver ") else {
                continue;
            };
            let address: std::net::Ipv4Addr = server.parse()?;
            assert!(
                !address.is_private()
                    && !address.is_loopback()
                    && !address.is_link_local()
                    && !address.is_multicast()
                    && !address.is_unspecified(),
                "{address}"
            );
            assert!(
                !LOCAL_IPV4.iter().any(|range| in_range(address, range)),
                "{address} denied to the services"
            );
        }
        // The check of the ranges is right: it sees a local address.
        assert!(in_range(
            std::net::Ipv4Addr::new(100, 64, 1, 1),
            &LOCAL_IPV4[3]
        ));
        assert_eq!(
            SERVICE_RESOLVER,
            "BindReadOnlyPaths=/opt/nabz/share/applis/resolv.conf:/etc/resolv.conf"
        );
        Ok(())
    }

    /// The units of the example service (`nabz-rs/exemples/clignote/`)
    /// are those nabz writes: authors read them there, test-systemd.sh
    /// checks them with systemd-analyze.
    #[test]
    fn unites_de_l_exemple() -> anyhow::Result<()> {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../exemples/clignote");
        let manifest = Manifest::parse(&std::fs::read_to_string(example.join(MANIFEST))?)
            .map_err(anyhow::Error::msg)?;
        assert_eq!(manifest.kind, Kind::Service);
        let unit = external_unit(Path::new("/opt/nabz-applis"), &name("clignote")?);
        let written = std::fs::read_to_string(example.join("unites/nabz-appli-clignote.service"))?;
        let expected = public_form(&unit);
        assert_eq!(
            written, expected,
            "exemples/clignote/unites/nabz-appli-clignote.service should be:\n{expected}"
        );
        // The version of the example is that of its crate.
        let cargo = std::fs::read_to_string(example.join("Cargo.toml"))?;
        assert!(cargo.contains(&format!("\nversion = \"{}\"\n", manifest.version)));
        Ok(())
    }

    /// The applications of this repository (`nabz-rs/applis/<name>/`)
    /// follow the contract: manifest, units, and the nginx site.
    #[test]
    fn applis_du_depot() -> anyhow::Result<()> {
        let applis = Path::new(env!("CARGO_MANIFEST_DIR")).join("../applis");
        let installed = installed(&Folders {
            nabz: &applis,
            external: Path::new("/nonexistent"),
        });
        assert!(!installed.is_empty(), "{}", applis.display());
        for Appli { name, manifest, .. } in installed {
            let folder = applis.join(name.as_str());
            let units = Units {
                service: std::fs::read_to_string(folder.join(name.service_unit()))?,
                socket: Some(std::fs::read_to_string(folder.join(name.socket_unit()))?),
            };
            let program = format!("/opt/nabz/applis/{name}/{}", name.program());
            check_units(&name, &manifest, &program, &units).map_err(anyhow::Error::msg)?;
            // Its program takes arguments (`serve`).
            assert!(
                units
                    .service
                    .lines()
                    .any(|line| line.starts_with(&format!("ExecStart={program} "))),
                "{name}: ExecStart={program}"
            );
        }
        let site =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("nginx-site.conf"))?;
        assert!(site.contains("location ~ \"^/applis/(?<appli>[a-z][a-z0-9-]{0,30})/\""));
        assert!(site.contains("proxy_pass http://unix:/run/nabz-appli-$appli.sock;"));
        Ok(())
    }
}
