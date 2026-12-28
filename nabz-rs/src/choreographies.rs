//! nabz plays the choreographies composed in the page Choreographies of
//! nabweb-rs: the files and their contract are described in the crate
//! nabchor. The choice of a usage is read when the service plays, so a
//! change in the page applies at once; a choreography deleted since it was
//! chosen gives the usual one of the service back (None).

use std::io::ErrorKind;
use std::path::PathBuf;

use nabchor::{LIBRARY, LOOPED, Saved, USAGES, Usages, resource, valid_name};
use serde_json::{Value, json};

pub use nabchor::Usage;

use crate::services::DATA_DIR;

/// The saved choreographies, under the data directory.
pub struct Library {
    /// [`DATA_DIR`](crate::services::DATA_DIR) on the rabbit.
    data_dir: PathBuf,
}

impl Default for Library {
    fn default() -> Library {
        Library {
            data_dir: PathBuf::from(DATA_DIR),
        }
    }
}

/// A command that plays a choreography alone (a tag, /danse, the tai chi).
pub fn command(choreography: &str, expiration: &str) -> Value {
    json!({
        "type": "command",
        "sequence": [{"choreography": choreography}],
        "expiration": expiration,
    })
}

impl Library {
    #[cfg(test)]
    pub fn at(data_dir: &std::path::Path) -> Library {
        Library {
            data_dir: data_dir.to_owned(),
        }
    }

    fn folder(&self) -> PathBuf {
        self.data_dir.join(LIBRARY)
    }

    /// usages.json; absent or unreadable: nothing chosen (logged).
    async fn usages(&self) -> Usages {
        let path = self.data_dir.join(USAGES);
        match tokio::fs::read_to_string(&path).await {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                tracing::warn!(%error, "usages.json of the choreographies unreadable");
                Usages::default()
            }),
            Err(error) if error.kind() == ErrorKind::NotFound => Usages::default(),
            Err(error) => {
                tracing::warn!(%error, "usages.json of the choreographies unreadable");
                Usages::default()
            }
        }
    }

    /// The resource of `name` for nabd, if it is still saved (its model and
    /// the file played).
    async fn resource(&self, name: &str, looped: bool) -> Option<String> {
        if !valid_name(name) {
            return None;
        }
        let folder = self.folder();
        let played = if looped {
            folder.join(LOOPED).join(format!("{name}.chor"))
        } else {
            folder.join(format!("{name}.chor"))
        };
        let model = folder.join(format!("{name}.json"));
        let present = tokio::fs::try_exists(played).await.unwrap_or(false)
            && tokio::fs::try_exists(model).await.unwrap_or(false);
        present.then(|| resource(name, looped))
    }

    /// The choreography chosen for `usage` (None: the usual one).
    pub async fn chosen(&self, usage: Usage) -> Option<String> {
        let usages = self.usages().await;
        self.resource(usages.chosen(usage)?, usage.looped()).await
    }

    /// Puts the choreography chosen for `usage` in the first item of the
    /// body (a message: its signature keeps its usual lights) or of the
    /// sequence (a command); the packet is left as is for the usual one.
    pub async fn apply(&self, usage: Usage, packet: &mut Value) {
        let Some(resource) = self.chosen(usage).await else {
            return;
        };
        let items = if packet["type"] == "message" {
            "body"
        } else {
            "sequence"
        };
        if let Some(item) = packet
            .get_mut(items)
            .and_then(|items| items.get_mut(0))
            .and_then(Value::as_object_mut)
        {
            item.insert("choreography".to_owned(), Value::String(resource));
        }
    }

    /// The choreography of a tag of the application nabchor.
    pub async fn for_tag(&self, uid: &str) -> Option<String> {
        let usages = self.usages().await;
        self.resource(usages.of_tag(uid)?, false).await
    }

    /// The choreography `name`, played on demand (Telegram).
    pub async fn named(&self, name: &str) -> Option<String> {
        self.resource(name, false).await
    }

    /// The saved choreography `name`, its title and its model (what the
    /// page composed), to send it to another rabbit (the warren); None if
    /// it is not saved, or not valid.
    pub async fn model(&self, name: &str) -> Option<Saved> {
        if !valid_name(name) {
            return None;
        }
        let text = tokio::fs::read_to_string(self.folder().join(format!("{name}.json")))
            .await
            .ok()?;
        Saved::parse(&text)
    }

    /// The saved choreographies, as the page lists them: (name, title), by
    /// title; models that are not valid, or without their file, left out.
    pub async fn saved(&self) -> Vec<(String, String)> {
        let mut saved = Vec::new();
        let Ok(mut entries) = tokio::fs::read_dir(self.folder()).await else {
            return saved;
        };
        loop {
            let entry = match entries.next_entry().await {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, "choreographies not all listed");
                    break;
                }
            };
            let file_name = entry.file_name();
            let Some(name) = file_name
                .to_str()
                .and_then(|name| name.strip_suffix(".json"))
            else {
                continue;
            };
            if self.resource(name, false).await.is_none() {
                continue;
            }
            if let Ok(text) = tokio::fs::read_to_string(entry.path()).await
                && let Some(model) = Saved::parse(&text)
            {
                saved.push((name.to_owned(), model.title));
            }
        }
        saved.sort_by(|(a, x), (b, y)| (x.to_lowercase(), a).cmp(&(y.to_lowercase(), b)));
        saved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = r#"{"tempo_ms": 100, "steps": [{"ticks": 1}]}"#;

    fn write_saved(folder: &std::path::Path, name: &str, title: &str) -> anyhow::Result<()> {
        std::fs::write(folder.join(format!("{name}.chor")), [0, 1, 10, 1, 0])?;
        std::fs::write(folder.join(format!("boucle/{name}.chor")), [0, 1, 10, 1, 0])?;
        let title = serde_json::to_string(title)?;
        let model = format!(r#"{{"title": {title}, "choreography": {MODEL}}}"#);
        std::fs::write(folder.join(format!("{name}.json")), model)?;
        Ok(())
    }

    fn library() -> anyhow::Result<(tempfile::TempDir, Library)> {
        let directory = tempfile::tempdir()?;
        let folder = directory.path().join(LIBRARY);
        std::fs::create_dir_all(folder.join("boucle"))?;
        std::fs::create_dir_all(directory.path().join("nabchor/etat"))?;
        write_saved(&folder, "fete", "Fête")?;
        write_saved(&folder, "calme", "calme")?;
        // A model without its .chor, a file that is not a model, a title
        // that the page would refuse, a looped file without its model.
        std::fs::write(folder.join("orpheline.json"), r#"{"title": "Orpheline"}"#)?;
        std::fs::write(folder.join("cassee.chor"), [0])?;
        std::fs::write(folder.join("cassee.json"), "pas du JSON")?;
        std::fs::write(folder.join("vide.chor"), [0])?;
        let untitled = format!(r#"{{"title": "", "choreography": {MODEL}}}"#);
        std::fs::write(folder.join("vide.json"), untitled)?;
        std::fs::write(folder.join("boucle/seule.chor"), [0])?;
        let library = Library::at(directory.path());
        Ok((directory, library))
    }

    fn write_usages(directory: &tempfile::TempDir, text: &str) -> anyhow::Result<()> {
        Ok(std::fs::write(directory.path().join(USAGES), text)?)
    }

    #[tokio::test]
    async fn choices() -> anyhow::Result<()> {
        let (directory, library) = library()?;
        // No usages.json: every service keeps its usual choreography.
        assert_eq!(library.chosen(Usage::Message).await, None);
        write_usages(
            &directory,
            r#"{"usages": {"message": "fete", "taichi": "fete", "chime": "partie", "sleep": "../x",
                "wakeup": "seule"}, "tags": {"d0:02": "calme"}}"#,
        )?;
        // With a sound: the looped version; alone: the plain one.
        assert_eq!(
            library.chosen(Usage::Message).await.as_deref(),
            Some("nabchor/boucle/fete.chor")
        );
        assert_eq!(
            library.chosen(Usage::Taichi).await.as_deref(),
            Some("nabchor/fete.chor")
        );
        // Deleted since, a name that is not one, a looped file without its
        // model: the usual one.
        assert_eq!(library.chosen(Usage::Chime).await, None);
        assert_eq!(library.chosen(Usage::Sleep).await, None);
        assert_eq!(library.chosen(Usage::Wakeup).await, None);
        assert_eq!(
            library.for_tag("d0:02").await.as_deref(),
            Some("nabchor/calme.chor")
        );
        assert_eq!(library.for_tag("d0:03").await, None);
        // An unreadable file: the usual ones.
        write_usages(&directory, "{")?;
        assert_eq!(library.chosen(Usage::Message).await, None);
        Ok(())
    }

    #[tokio::test]
    async fn applied_to_the_packets() -> anyhow::Result<()> {
        let (directory, library) = library()?;
        write_usages(
            &directory,
            r#"{"usages": {"message": "fete", "taichi": "calme"}}"#,
        )?;
        let mut message = json!({"type": "message", "signature": {"audio": ["a.mp3"]},
            "body": [{"audio": ["m.mp3"], "choreography": "urn:x-chor:streaming"}]});
        library.apply(Usage::Message, &mut message).await;
        assert_eq!(
            message["body"][0]["choreography"],
            "nabchor/boucle/fete.chor"
        );
        assert_eq!(message["signature"], json!({"audio": ["a.mp3"]}));
        let mut taichi = command("nabtaichid/taichi.chor", "2026-12-04T12:00:00Z");
        library.apply(Usage::Taichi, &mut taichi).await;
        assert_eq!(taichi["sequence"][0]["choreography"], "nabchor/calme.chor");
        // Nothing chosen: unchanged.
        let mut chime = json!({"type": "message", "body": [{"audio": ["c.mp3"]}]});
        let before = chime.clone();
        library.apply(Usage::Chime, &mut chime).await;
        assert_eq!(chime, before);
        Ok(())
    }

    #[tokio::test]
    async fn saved_as_the_page_lists_them() -> anyhow::Result<()> {
        let (_directory, library) = library()?;
        assert_eq!(
            library.saved().await,
            vec![
                ("calme".to_owned(), "calme".to_owned()),
                ("fete".to_owned(), "Fête".to_owned())
            ]
        );
        assert_eq!(
            library.named("fete").await.as_deref(),
            Some("nabchor/fete.chor")
        );
        assert_eq!(library.named("fete;x").await, None);
        assert_eq!(library.named("orpheline").await, None);
        Ok(())
    }

    /// The model sent to another rabbit: only a saved one, valid.
    #[tokio::test]
    async fn model_to_send() -> anyhow::Result<()> {
        let (_directory, library) = library()?;
        let model = library.model("fete").await;
        assert_eq!(
            model.map(|model| (model.title, model.choreography.steps.len())),
            Some(("Fête".to_owned(), 1))
        );
        for refused in ["orpheline", "cassee", "absente", "../fete", "vide"] {
            assert!(library.model(refused).await.is_none(), "{refused}");
        }
        Ok(())
    }
}
