//! The third-party applications ("applis", docs/applications-tierces.md):
//! programs with a web page of their own, installed apart from nabz, which
//! nabweb-rs shows on the Services page (`pages/applis.rs`) and protects
//! with its password (route `/session`, asked by nginx). Not to be confused
//! with the applications of the NFC tags (`nabtags`).
//!
//! Each one has a folder `/opt/nabz/applis/<name>/` with its manifest
//! `manifeste.json` ([`Manifest`]) and its program `nabz-<name>`; its
//! systemd units are `nabz-appli-<name>.socket` (the socket
//! `/run/nabz-appli-<name>.sock`, which nginx serves under
//! `/applis/<name>/`) and `nabz-appli-<name>.service`. The folder name is
//! the identity of the application. A folder or a manifest that is a
//! symbolic link is refused, here as by the tool `nabweb-appli` (sudo).

use std::path::Path;

use serde::Deserialize;

/// Name of the manifest in the folder of an application.
pub const MANIFEST: &str = "manifeste.json";
/// A larger manifest is refused unread.
const MAX_MANIFEST_BYTES: u64 = 16 * 1024;
/// Longest name: a first letter and 30 more characters.
pub const MAX_NAME: usize = 31;
const MAX_TITLE: usize = 40;
const MAX_DESCRIPTION: usize = 400;
const MAX_VERSION: usize = 20;

/// The name of an application: `[a-z][a-z0-9-]{0,30}`, the same rule as
/// nginx's location and the tool `nabweb-appli`. Its folder, its units, the
/// address of its page.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppliName(String);

impl AppliName {
    pub fn parse(name: &str) -> Option<AppliName> {
        let mut bytes = name.bytes();
        let valid = bytes.next().is_some_and(|first| first.is_ascii_lowercase())
            && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && name.len() <= MAX_NAME;
        valid.then(|| AppliName(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The socket unit, which the card starts and stops.
    pub fn socket_unit(&self) -> String {
        format!("nabz-appli-{}.socket", self.0)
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

impl Texts {
    fn valid(&self, max_chars: usize) -> bool {
        [&self.fr, &self.en].iter().all(|text| {
            let count = text.chars().count();
            count > 0 && count <= max_chars && !text.chars().any(char::is_control)
        })
    }

    pub fn of(&self, lang: crate::i18n::Lang) -> &str {
        match lang {
            crate::i18n::Lang::French => &self.fr,
            crate::i18n::Lang::English => &self.en,
        }
    }
}

/// `manifeste.json`: what the Services page shows of an application. Its
/// name is its folder; its program, `nabz-<name>`, is named by its unit.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// Name shown, 40 characters at most.
    pub title: Texts,
    /// One or two sentences, 400 characters at most.
    pub description: Texts,
    /// Version of the application (digits, letters, `.`, `+`, `-`).
    pub version: String,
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
        Ok(())
    }
}

/// An installed application: its name (its folder) and its manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Appli {
    pub name: AppliName,
    pub manifest: Manifest,
}

/// The application `name` installed in `directory`: a real folder (not a
/// symbolic link) holding a regular manifest.
pub fn read(directory: &Path, name: &str) -> Result<Appli, String> {
    let name = AppliName::parse(name).ok_or_else(|| format!("name {name:?}"))?;
    let folder = directory.join(name.as_str());
    let path = folder.join(MANIFEST);
    let regular = |path: &Path, is_kind: fn(&std::fs::FileType) -> bool| {
        std::fs::symlink_metadata(path)
            .map_err(|error| format!("{}: {error}", path.display()))
            .and_then(|metadata| {
                if is_kind(&metadata.file_type()) {
                    Ok(metadata)
                } else {
                    Err(format!(
                        "{}: not a folder or file of its own",
                        path.display()
                    ))
                }
            })
    };
    regular(&folder, std::fs::FileType::is_dir)?;
    if regular(&path, std::fs::FileType::is_file)?.len() > MAX_MANIFEST_BYTES {
        return Err(format!("{}: too large", path.display()));
    }
    let text =
        std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let manifest =
        Manifest::parse(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(Appli { name, manifest })
}

/// The applications installed in `directory`, by name; the invalid ones
/// are logged and left out. No folder: none.
pub fn installed(directory: &Path) -> Vec<Appli> {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return Vec::new();
    };
    let mut applis: Vec<Appli> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            match read(directory, &name) {
                Ok(appli) => Some(appli),
                Err(error) => {
                    tracing::warn!("third-party application left out: {error}");
                    None
                }
            }
        })
        .collect();
    applis.sort_by(|a, b| a.name.cmp(&b.name));
    applis
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUDOKU: &str = r#"{
        "title": {"fr": "Sudoku", "en": "Sudoku"},
        "description": {"fr": "Une grille.", "en": "A grid."},
        "version": "0.1.4"
    }"#;

    #[test]
    fn noms() {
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
            &format!("a{}", "b".repeat(31)),
        ] {
            assert!(AppliName::parse(name).is_none(), "{name:?}");
        }
        let sudoku = AppliName::parse("sudoku");
        assert_eq!(
            sudoku.map(|name| name.socket_unit()).as_deref(),
            Some("nabz-appli-sudoku.socket")
        );
    }

    #[test]
    fn manifestes() -> anyhow::Result<()> {
        let manifest = Manifest::parse(SUDOKU).map_err(anyhow::Error::msg)?;
        assert_eq!(manifest.title.of(crate::i18n::Lang::French), "Sudoku");
        assert_eq!(
            manifest.description.of(crate::i18n::Lang::English),
            "A grid."
        );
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
        ] {
            assert!(changed(from, to).is_err(), "{to}");
        }
        assert!(Manifest::parse("not json").is_err());
        Ok(())
    }

    #[test]
    fn applis_installees() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        assert!(installed(&directory.path().join("absent")).is_empty());
        let install = |folder: &str, text: &str| -> anyhow::Result<()> {
            std::fs::create_dir_all(directory.path().join(folder))?;
            std::fs::write(directory.path().join(folder).join(MANIFEST), text)?;
            Ok(())
        };
        install("sudoku", SUDOKU)?;
        install("echecs", SUDOKU)?;
        // Invalid folder name, invalid manifest, no manifest, too large:
        // left out.
        install("Majuscule", SUDOKU)?;
        install("invalide", "{}")?;
        std::fs::create_dir(directory.path().join("vide"))?;
        install("grand", &SUDOKU.replace("A grid.", &" ".repeat(20_000)))?;
        std::fs::write(directory.path().join("fichier"), "")?;
        // Symbolic links: a folder, a manifest, both refused.
        std::os::unix::fs::symlink(
            directory.path().join("sudoku"),
            directory.path().join("lien"),
        )?;
        std::fs::create_dir(directory.path().join("manifeste-lie"))?;
        std::os::unix::fs::symlink(
            directory.path().join("sudoku").join(MANIFEST),
            directory.path().join("manifeste-lie").join(MANIFEST),
        )?;
        let names: Vec<String> = installed(directory.path())
            .into_iter()
            .map(|appli| appli.name.to_string())
            .collect();
        assert_eq!(names, ["echecs", "sudoku"]);
        for refused in ["lien", "manifeste-lie", "../sudoku", "vide"] {
            assert!(read(directory.path(), refused).is_err(), "{refused}");
        }
        assert!(read(directory.path(), "sudoku").is_ok());
        Ok(())
    }

    /// The applications of this repository (`nabz-rs/applis/<name>/`)
    /// follow the contract: manifest, units, and the nginx site.
    #[test]
    fn applis_du_depot() -> anyhow::Result<()> {
        let applis = Path::new(env!("CARGO_MANIFEST_DIR")).join("../applis");
        let installed = installed(&applis);
        assert!(!installed.is_empty(), "{}", applis.display());
        for Appli { name, .. } in installed {
            let folder = applis.join(name.as_str());
            let service =
                std::fs::read_to_string(folder.join(format!("nabz-appli-{name}.service")))?;
            let socket = std::fs::read_to_string(folder.join(format!("nabz-appli-{name}.socket")))?;
            let has = |unit: &str, line: &str| unit.lines().any(|l| l == line);
            let program = format!("/opt/nabz/applis/{name}/nabz-{name}");
            assert!(
                service
                    .lines()
                    .any(|line| line.starts_with(&format!("ExecStart={program} "))),
                "{name}: ExecStart={program}"
            );
            for line in [
                "DynamicUser=yes",
                &format!("Requires=nabz-appli-{name}.socket"),
                &format!("StateDirectory=nabz-appli-{name}"),
                "NoNewPrivileges=yes",
                "ProtectSystem=strict",
                "PrivateDevices=yes",
                "CapabilityBoundingSet=",
                "RestrictAddressFamilies=AF_UNIX AF_INET",
                "ProtectProc=invisible",
                "ProcSubset=pid",
                "IPAddressAllow=localhost",
                "IPAddressDeny=any",
                "SystemCallFilter=@system-service",
                "PrivateUsers=yes",
            ] {
                assert!(has(&service, line), "{name}: {line}");
            }
            assert!(
                service.lines().any(|line| line.starts_with("MemoryMax=")),
                "{name}: MemoryMax"
            );
            assert!(!has(&service, "[Install]"), "{name}: the socket starts it");
            for line in [
                &format!("ListenStream=/run/nabz-appli-{name}.sock"),
                "SocketUser=www-data",
                "SocketGroup=www-data",
                "SocketMode=0600",
                "[Install]",
                "WantedBy=sockets.target",
            ] {
                assert!(has(&socket, line), "{name}: {line}");
            }
        }
        let site =
            std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("nginx-site.conf"))?;
        assert!(site.contains("location ~ \"^/applis/(?<appli>[a-z][a-z0-9-]{0,30})/\""));
        assert!(site.contains("proxy_pass http://unix:/run/nabz-appli-$appli.sock;"));
        Ok(())
    }
}
