//! The lines of the journal of the daemons of nabz, one format for all
//! ([`init`]): the level at the head of the line, with neither date
//! (journald dates the lines) nor colour, as `/journal` looks for it
//! (`paquet/nabz-aide-distance`). When the output is the journal, each line
//! starts with its syslog priority as sd-daemon writes it (`<3>` an error,
//! `<4>` a warning, `<6>` an information, `<7>` a detail): journald takes it
//! off the line and files the line at that priority (`SyslogLevelPrefix=`,
//! on by default), so `journalctl -p warning` sees the warnings and the
//! errors. Elsewhere (a terminal, a test, a pipe) the lines stay as they
//! were, coloured in a terminal.
//!
//! One event is one line: a newline or a carriage return inside it (a text
//! come from a server, a panic) is written `\n` or `\r`. Its second line
//! would otherwise be read by journald as another line, its priority told
//! by whatever it starts with (`<0>`: an emergency), and by `/journal` as an
//! error or a warning of its own. A panic is an error of the journal too.

use std::ffi::OsStr;
use std::fs::Metadata;
use std::io::IsTerminal;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::{DefaultFields, Format, Full, Writer};
use tracing_subscriber::fmt::{self, FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::{Filter, Layer, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Registry};

/// Sets the lines of the daemon, on its standard output, for what `filter`
/// lets through: [`from_env`], or a level
/// (`tracing::level_filters::LevelFilter::INFO`) where the parser of
/// `RUST_LOG` would double the size of the program. A panic is written as
/// an error, then as Rust writes it (on the standard error).
pub fn init(filter: impl Filter<Registry> + Send + Sync + 'static) {
    let journal = stdout_is_journal();
    let ansi = !journal && std::io::stdout().is_terminal();
    tracing_subscriber::registry()
        .with(
            layer(journal, std::io::stdout)
                .with_ansi(ansi)
                .with_filter(filter),
        )
        .init();
    let rust = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!(target: "panic", "{panic}");
        rust(panic);
    }));
}

/// The filter of `RUST_LOG`, else information and above.
pub fn from_env() -> EnvFilter {
    EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"))
}

/// The layer that writes the lines to `writer`, one line per event, with
/// their priority ahead if `journal`; without colour, unless asked after
/// (`with_ansi(true)`, as [`init`] does in a terminal).
pub fn layer<S, W>(journal: bool, writer: W) -> fmt::Layer<S, DefaultFields, Lines, W>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    W: for<'w> MakeWriter<'w> + 'static,
{
    fmt::layer()
        .event_format(Lines {
            journal,
            format: fmt::format().without_time(),
        })
        .with_writer(writer)
        .with_ansi(false)
}

/// The format of a line: that of tracing without date, after the
/// priority of its level if `journal`, on one line ([`OneLine`]).
pub struct Lines {
    journal: bool,
    format: Format<Full, ()>,
}

impl<S, N> FormatEvent<S, N> for Lines
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        if self.journal {
            write!(writer, "<{}>", priority(*event.metadata().level()))?;
        }
        // The colours of the writer kept: a new writer has none.
        let format = self.format.clone().with_ansi(writer.has_ansi_escapes());
        let mut line = OneLine {
            out: writer.by_ref(),
            newline: false,
        };
        format.format_event(context, Writer::new(&mut line), event)?;
        if line.newline {
            writer.write_char('\n')?;
        }
        Ok(())
    }
}

/// The text of an event, written on one line: each newline and carriage
/// return inside it escaped (`\n`, `\r`), the last newline, that of the
/// end of the line, kept.
struct OneLine<'w> {
    out: Writer<'w>,
    /// A newline read, not written yet: escaped if more text follows.
    newline: bool,
}

impl std::fmt::Write for OneLine<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let mut rest = text;
        while !rest.is_empty() {
            if std::mem::take(&mut self.newline) {
                self.out.write_str("\\n")?;
            }
            let end = rest.find(['\n', '\r']).unwrap_or(rest.len());
            self.out.write_str(&rest[..end])?;
            match rest.as_bytes().get(end) {
                Some(b'\n') => self.newline = true,
                Some(_) => self.out.write_str("\\r")?,
                None => {}
            }
            rest = rest.get(end + 1..).unwrap_or_default();
        }
        Ok(())
    }
}

/// The syslog priority of a level (sd-daemon.h): `SD_ERR`, `SD_WARNING`,
/// `SD_INFO`, `SD_DEBUG` for the debug and trace levels.
fn priority(level: Level) -> u8 {
    match level {
        Level::ERROR => 3,
        Level::WARN => 4,
        Level::INFO => 6,
        _ => 7,
    }
}

/// Whether the standard output is the journal: systemd says which stream
/// it gave (`JOURNAL_STREAM`, its device and inode); an output redirected
/// since (a program started by a daemon, its output read) is not.
fn stdout_is_journal() -> bool {
    let Some(stream) = std::env::var_os("JOURNAL_STREAM") else {
        return false;
    };
    std::io::stdout()
        .as_fd()
        .try_clone_to_owned()
        .and_then(|output| std::fs::File::from(output).metadata())
        .is_ok_and(|output| is_stream(&stream, &output))
}

/// Whether `stream` (`JOURNAL_STREAM`: `device:inode`) names the file of
/// `output`.
fn is_stream(stream: &OsStr, output: &Metadata) -> bool {
    stream.to_str() == Some(format!("{}:{}", output.dev(), output.ino()).as_str())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// The bytes written, shared by the clones.
    #[derive(Clone, Default)]
    struct Written(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Written {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if let Ok(mut written) = self.0.lock() {
                written.extend_from_slice(bytes);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// The lines written for one event of each level.
    fn lines(journal: bool) -> String {
        let written = Written::default();
        let writer = written.clone();
        let subscriber =
            tracing_subscriber::registry().with(layer(journal, move || writer.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::error!(error = "refused", "ears stuck");
            tracing::warn!(lost = 3, "relay lost");
            tracing::info!("setting read");
            tracing::debug!("detail");
            tracing::trace!("step");
        });
        let bytes = written
            .0
            .lock()
            .map(|bytes| bytes.clone())
            .unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// For journald: the priority, then the line as it always was.
    #[test]
    fn journal_lines_start_with_their_priority() {
        assert_eq!(
            lines(true),
            "<3>ERROR nablog::tests: ears stuck error=\"refused\"\n\
             <4> WARN nablog::tests: relay lost lost=3\n\
             <6> INFO nablog::tests: setting read\n\
             <7>DEBUG nablog::tests: detail\n\
             <7>TRACE nablog::tests: step\n"
        );
    }

    /// Elsewhere (a terminal, a test, a pipe): the level at the head, nothing
    /// before, no colour.
    #[test]
    fn other_lines_stay_readable() {
        assert_eq!(
            lines(false),
            "ERROR nablog::tests: ears stuck error=\"refused\"\n \
             WARN nablog::tests: relay lost lost=3\n \
             INFO nablog::tests: setting read\n\
             DEBUG nablog::tests: detail\n\
             TRACE nablog::tests: step\n"
        );
    }

    /// A newline or a carriage return inside an event (a message, a
    /// field): escaped, one event one line; no false line for journald
    /// (`<0>`, an emergency) nor for `/journal`.
    #[test]
    fn one_event_one_line() {
        let written = Written::default();
        let writer = written.clone();
        let subscriber = tracing_subscriber::registry().with(layer(true, move || writer.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!("a\n<0>b");
            tracing::info!(body = "x\r\ny\n", "c\rend\n");
        });
        let bytes = written
            .0
            .lock()
            .map(|bytes| bytes.clone())
            .unwrap_or_default();
        assert_eq!(
            String::from_utf8_lossy(&bytes),
            "<4> WARN nablog::tests: a\\n<0>b\n\
             <6> INFO nablog::tests: c\\rend\\n body=\"x\\r\\ny\\n\"\n"
        );
    }

    /// `JOURNAL_STREAM` names one file: that one only, written exactly.
    #[test]
    fn journal_stream_names_one_file() -> anyhow::Result<()> {
        let file = std::env::current_exe()?.metadata()?;
        let named = format!("{}:{}", file.dev(), file.ino());
        assert!(is_stream(OsStr::new(&named), &file));
        for other in [
            format!("{}:{}", file.dev(), file.ino() + 1),
            format!("{}:{}", file.dev() + 1, file.ino()),
            format!("{named} "),
            format!("{}", file.ino()),
            String::new(),
        ] {
            assert!(!is_stream(OsStr::new(&other), &file), "{other}");
        }
        Ok(())
    }
}
