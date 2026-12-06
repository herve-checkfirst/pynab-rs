//! A podcast's RSS feed, read without the network: its latest episode that
//! the rabbit can play (an enclosure in mp3, AAC, Ogg Vorbis or FLAC).

use std::borrow::Cow;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event as Xml};

/// Extensions of the episodes on the SD card, one per format nabd-rs plays
/// (it finds the format from the content; the extension only helps it).
pub const EXTENSIONS: [&str; 5] = ["mp3", "m4a", "aac", "ogg", "flac"];
/// Longest title kept (column `episode_title` of migration 0004_podcasts).
pub const MAX_TITLE: usize = 300;
/// Longest guid kept (column `episode_guid` of migration 0004_podcasts).
pub const MAX_GUID: usize = 500;

/// The latest episode of a feed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Episode {
    /// Identifier in the feed (`guid`, else the URL of its audio without
    /// its query, which may change from one reading to the next).
    pub guid: String,
    pub title: String,
    /// http(s) URL of the audio file.
    pub url: String,
    /// One of EXTENSIONS.
    pub extension: &'static str,
}

/// Why a feed gives no episode to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoEpisode {
    /// Not an RSS feed that can be read.
    Unreadable,
    /// No episode with an audio file at an http(s) address.
    Empty,
    /// The latest episode is in a format the rabbit cannot play (Opus,
    /// video…).
    Unsupported,
}

/// The field of the item whose text is being read.
#[derive(Debug, Clone, Copy)]
enum Field {
    Guid,
    Title,
}

/// The item being read; an empty `enclosure_url`: no enclosure yet.
#[derive(Default)]
struct Item {
    guid: String,
    title: String,
    enclosure_url: String,
    enclosure_type: String,
}

impl Item {
    fn push(&mut self, field: Field, text: &str) {
        match field {
            Field::Guid => self.guid.push_str(text),
            Field::Title => self.title.push_str(text),
        }
    }

    /// The episode, if its enclosure is an http(s) audio file the rabbit
    /// plays.
    fn episode(self) -> Result<Episode, NoEpisode> {
        let url = self.enclosure_url;
        // Another scheme (file://…) is no audio for the rabbit to fetch.
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err(NoEpisode::Empty);
        }
        let without_query = url.split(['?', '#']).next().unwrap_or_default();
        let extension = audio_extension(&self.enclosure_type, &without_query.to_lowercase())
            .ok_or(NoEpisode::Unsupported)?;
        let guid = match self.guid.trim() {
            "" => without_query,
            guid => guid,
        };
        Ok(Episode {
            guid: cut(guid, MAX_GUID),
            title: cut(self.title.trim(), MAX_TITLE),
            extension,
            url,
        })
    }
}

/// The extension of an enclosure the rabbit plays, from its MIME type (a
/// parameter `codecs=opus` included), else, for a missing or vague type,
/// from the extension of its path (lowercase, without the query).
fn audio_extension(mime_type: &str, path: &str) -> Option<&'static str> {
    let (mime, parameters) = mime_type.split_once(';').unwrap_or((mime_type, ""));
    if parameters.contains("opus") || path.ends_with(".opus") {
        return None;
    }
    match mime.trim() {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" | "audio/x-mp3" | "audio/x-mpeg" => Some("mp3"),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => Some("m4a"),
        "audio/aac" | "audio/x-aac" | "audio/aacp" => Some("aac"),
        "audio/ogg" | "audio/vorbis" | "audio/x-vorbis" | "application/ogg" => Some("ogg"),
        "audio/flac" | "audio/x-flac" => Some("flac"),
        // A missing or vague type: the extension of the path tells.
        "" | "application/octet-stream" | "binary/octet-stream" => {
            let (_, extension) = path.rsplit_once('.')?;
            let extension = if extension == "oga" { "ogg" } else { extension };
            EXTENSIONS
                .iter()
                .find(|known| **known == extension)
                .copied()
        }
        // Any other type is no audio the rabbit plays (video, Opus…).
        _ => None,
    }
}

/// At most `max` characters.
fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The text of a feed: UTF-8, else the encoding its XML declaration names
/// (ISO-8859-1, Windows-1252…), else UTF-8 with the faulty bytes replaced.
pub fn text(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    match declared_encoding(bytes).and_then(encoding_rs::Encoding::for_label) {
        Some(encoding) => encoding.decode_without_bom_handling(bytes).0,
        None => String::from_utf8_lossy(bytes),
    }
}

/// The label of `encoding="…"` in the XML declaration, if any.
fn declared_encoding(bytes: &[u8]) -> Option<&[u8]> {
    let declaration = bytes.strip_prefix(b"<?xml")?;
    let declaration = &declaration[..declaration.iter().position(|byte| *byte == b'>')?];
    let start = declaration
        .windows(b"encoding=".len())
        .position(|window| window == b"encoding=")?
        + b"encoding=".len();
    let quote = *declaration.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let label = declaration.get(start + 1..)?;
    Some(&label[..label.iter().position(|byte| *byte == quote)?])
}

/// The latest episode of an RSS feed: its first item (feeds list the
/// newest first) that has an audio enclosure. Only the start of a long
/// feed is needed: reading stops at the end of that item.
pub fn latest(xml: &str) -> Result<Episode, NoEpisode> {
    let mut reader = Reader::from_str(xml);
    let mut item: Option<Item> = None;
    let mut field: Option<Field> = None;
    let mut rss = false;
    loop {
        // Qualified names: <itunes:title> or <media:title> are not the
        // title of the item.
        match reader.read_event() {
            Ok(Xml::Start(start)) => {
                field = None;
                match start.name().as_ref() {
                    "rss" | "channel" => rss = true,
                    "item" => item = Some(Item::default()),
                    "guid" if item.is_some() => field = Some(Field::Guid),
                    "title" if item.is_some() => field = Some(Field::Title),
                    "enclosure" => enclosure(&start, item.as_mut()),
                    _ => {}
                }
            }
            Ok(Xml::Empty(empty)) if empty.name().as_ref() == "enclosure" => {
                enclosure(&empty, item.as_mut());
            }
            Ok(Xml::Text(text)) => {
                if let (Some(field), Some(item)) = (field, item.as_mut()) {
                    item.push(field, text.as_ref());
                }
            }
            Ok(Xml::GeneralRef(reference)) => {
                if let (Some(field), Some(item)) = (field, item.as_mut()) {
                    let resolved = match reference.resolve_char_ref() {
                        Ok(Some(character)) => Some(character),
                        _ => predefined(reference.as_ref()),
                    };
                    match resolved {
                        Some(character) => item.push(field, character.encode_utf8(&mut [0; 4])),
                        // An entity of HTML (&eacute;…), unknown to XML: kept
                        // as written rather than lost.
                        None => item.push(field, &format!("&{};", reference.as_ref())),
                    }
                }
            }
            Ok(Xml::CData(data)) => {
                if let (Some(field), Some(item)) = (field, item.as_mut()) {
                    item.push(field, data.as_ref());
                }
            }
            Ok(Xml::End(end)) => {
                field = None;
                if end.name().as_ref() == "item"
                    && let Some(read) = item.take()
                    && !read.enclosure_url.is_empty()
                {
                    return read.episode();
                }
            }
            Ok(Xml::Eof) => {
                return Err(if rss {
                    NoEpisode::Empty
                } else {
                    NoEpisode::Unreadable
                });
            }
            Err(_) => return Err(NoEpisode::Unreadable),
            Ok(_) => {}
        }
    }
}

/// The five entities predefined by XML.
fn predefined(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => return None,
    })
}

/// `<enclosure url="…" type="…"/>` of the item being read (the first one).
fn enclosure(element: &BytesStart, item: Option<&mut Item>) {
    let Some(item) = item else { return };
    if !item.enclosure_url.is_empty() {
        return;
    }
    let mut url = String::new();
    let mut mime_type = String::new();
    for attribute in element.attributes().flatten() {
        let value = attribute
            .normalized_value(quick_xml::XmlVersion::Implicit1_0)
            .map(|value| value.trim().to_owned())
            .unwrap_or_default();
        match attribute.key.local_name().as_ref() {
            "url" => url = value,
            "type" => mime_type = value.to_lowercase(),
            _ => {}
        }
    }
    if !url.is_empty() {
        item.enclosure_url = url;
        item.enclosure_type = mime_type;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Les histoires de Pompon</title>
    <item>
      <title><![CDATA[Épisode 12 : la carotte & le lapin]]></title>
      <itunes:title>La carotte et le lapin</itunes:title>
      <guid isPermaLink="false">pompon-12</guid>
      <enclosure url="https://podcasts.example.org/pompon/12.mp3?source=rss" length="12345" type="audio/mpeg"/>
    </item>
    <item>
      <title>Épisode 11</title>
      <enclosure url="https://podcasts.example.org/pompon/11.mp3" type="audio/mpeg"/>
    </item>
  </channel>
</rss>"#;

    /// The first item; <itunes:title> does not add to the title.
    #[test]
    fn latest_episode() {
        assert_eq!(
            latest(FEED),
            Ok(Episode {
                guid: "pompon-12".to_owned(),
                title: "Épisode 12 : la carotte & le lapin".to_owned(),
                url: "https://podcasts.example.org/pompon/12.mp3?source=rss".to_owned(),
                extension: "mp3",
            })
        );
    }

    /// A long feed cut after its first item still gives it.
    #[test]
    fn truncated_feed_still_gives_the_latest() {
        let cut = FEED
            .find("</item>")
            .map_or(FEED.len(), |end| end + "</item>".len());
        assert_eq!(
            latest(&FEED[..cut]).map(|episode| episode.guid),
            Ok("pompon-12".to_owned())
        );
    }

    #[test]
    fn escaped_title_and_no_guid() {
        let feed = r#"<rss><channel><item><title>A &amp; B &eacute;t&#233;</title>
            <enclosure url="http://example.org/a.mp3?ts=1" type=""/></item></channel></rss>"#;
        let episode = latest(feed);
        assert_eq!(
            episode.as_ref().map(|episode| episode.title.as_str()),
            Ok("A & B &eacute;té")
        );
        assert_eq!(
            episode.map(|episode| episode.guid),
            Ok("http://example.org/a.mp3".to_owned())
        );
    }

    /// Without a guid, a query that changes at each reading (tracking) does
    /// not make a new episode.
    #[test]
    fn guid_without_tracking_query() {
        let feed = |ts: &str| {
            format!(
                r#"<rss><channel><item><title>Lucie</title><enclosure url="https://cdn.example.org/lucie.mp3?ts={ts}" type="audio/mpeg"/></item></channel></rss>"#
            )
        };
        assert_eq!(
            latest(&feed("1")).map(|episode| episode.guid),
            latest(&feed("2")).map(|episode| episode.guid)
        );
    }

    #[test]
    fn items_without_audio_are_skipped() {
        let feed = r#"<rss><channel>
            <item><title>Annonce</title></item>
            <item><title>Vrai</title><enclosure url="https://example.org/v.mp3" type="audio/mpeg"/></item>
            </channel></rss>"#;
        assert_eq!(
            latest(feed).map(|episode| episode.title),
            Ok("Vrai".to_owned())
        );
    }

    #[test]
    fn no_episode() {
        assert_eq!(latest("pas du XML <<"), Err(NoEpisode::Unreadable));
        assert_eq!(
            latest("<html><body>404</body></html>"),
            Err(NoEpisode::Unreadable)
        );
        assert_eq!(
            latest("<rss><channel><title>Vide</title></channel></rss>"),
            Err(NoEpisode::Empty)
        );
        let video = r#"<rss><channel><item><enclosure url="https://example.org/e.mp4" type="video/mp4"/></item></channel></rss>"#;
        assert_eq!(latest(video), Err(NoEpisode::Unsupported));
        let local = r#"<rss><channel><item><enclosure url="file:///etc/passwd" type="audio/mpeg"/></item></channel></rss>"#;
        assert_eq!(latest(local), Err(NoEpisode::Empty));
    }

    /// The formats nabd-rs decodes, by type or by extension; Opus refused.
    #[test]
    fn audio_formats() {
        for (mime_type, path, extension) in [
            ("audio/mpeg", "/e", Some("mp3")),
            ("audio/x-m4a", "/e.m4a", Some("m4a")),
            ("audio/mp4", "/e", Some("m4a")),
            ("audio/aac", "/e", Some("aac")),
            ("audio/ogg", "/e.ogg", Some("ogg")),
            ("audio/ogg; codecs=vorbis", "/e", Some("ogg")),
            ("audio/flac", "/e", Some("flac")),
            ("", "/e.m4a", Some("m4a")),
            ("application/octet-stream", "/e.oga", Some("ogg")),
            ("", "/e", None),
            ("", "/e.wav", None),
            ("audio/ogg; codecs=opus", "/e.ogg", None),
            ("audio/ogg", "/e.opus", None),
            ("", "/e.opus", None),
            ("audio/opus", "/e", None),
            ("video/mp4", "/e.m4a", None),
            ("audio/x-ms-wma", "/e.wma", None),
        ] {
            assert_eq!(
                audio_extension(mime_type, path),
                extension,
                "{mime_type} {path}"
            );
        }
        let radio_france = r#"<rss><channel><item><title>Grand reportage</title>
            <enclosure url="https://proxycast.example.org/26822-09.11.2026.m4a" length="17152000" type="audio/x-m4a"/>
            </item></channel></rss>"#;
        assert_eq!(
            latest(radio_france).map(|episode| episode.extension),
            Ok("m4a")
        );
    }

    #[test]
    fn long_fields_are_cut() {
        let title = "t".repeat(1000);
        let feed = format!(
            r#"<rss><channel><item><title>{title}</title><guid>{title}</guid>
            <enclosure url="https://example.org/x.mp3" type="audio/mpeg"/></item></channel></rss>"#
        );
        let episode = latest(&feed);
        assert_eq!(
            episode
                .as_ref()
                .map(|episode| episode.title.chars().count()),
            Ok(MAX_TITLE)
        );
        assert_eq!(
            episode.map(|episode| episode.guid.chars().count()),
            Ok(MAX_GUID)
        );
    }

    /// A feed in ISO-8859-1 keeps its accents; UTF-8 is read as is.
    #[test]
    fn latin1_feed_keeps_its_accents() {
        let mut bytes =
            br#"<?xml version="1.0" encoding="ISO-8859-1"?><rss><channel><item><title>"#.to_vec();
        bytes.extend_from_slice(b"\xC9pisode de No\xEBl");
        bytes.extend_from_slice(
            br#"</title><enclosure url="https://example.org/n.mp3" type="audio/mpeg"/></item></channel></rss>"#,
        );
        assert_eq!(
            latest(&text(&bytes)).map(|episode| episode.title),
            Ok("Épisode de Noël".to_owned())
        );
        assert!(matches!(text("Noël".as_bytes()), Cow::Borrowed("Noël")));
        assert_eq!(
            declared_encoding(b"<?xml version='1.0' encoding='windows-1252'?>"),
            Some(&b"windows-1252"[..])
        );
        assert_eq!(declared_encoding(b"<rss>"), None);
    }
}
