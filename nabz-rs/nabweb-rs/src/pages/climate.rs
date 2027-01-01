//! The card of the room, the Room section of the Rabbit page (nabz 1.12):
//! the temperature and the humidity measured by the sensor of the board
//! (`hardware.climate` of nabd-rs's `gestalt`, [`nabclient::climate`]), the
//! history of the last day and week (table `nabd_climate_reading`, written by
//! nabz), the correction and the alerts (table `nabd_climate`, migration
//! 0014). nabd-rs reads the correction again at the `config-update` sent
//! after each change; nabz reads the alerts every minute.
//!
//! The history keeps the raw values of the board: the chart corrects them
//! with the correction of the table, as the measure of now (not the room of
//! `gestalt`: nabd-rs may not have read the correction again yet). In the
//! unit of the weather (°F if chosen there), at the time of the clock.
//!
//! Without a sensor (`climate: null`), the card says so and nothing else.
//! Its PUT has the rabbit tell the temperature now (the button of the
//! state of the Rabbit page), as nabz does for the action `climate`.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::http::StatusCode;
use axum::response::Response;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Unit, ZonedRound};
use nabclient::climate::{
    self, Air, Board, Climate, Correction, REFERENCE_HUMIDITY, Reading, Refusal, Speech,
    TOO_DRY_RANGE, TOO_HUMID_RANGE, Thresholds,
};
use nabvoices::Tone;
use serde_json::Value;
use tokio_postgres::Client;

use crate::app::{App, AppError, Sound, html, json_error, page_lang, play_now, refused_asleep};
use crate::auth::Session;
use crate::i18n::{Html, Lang, escape_html, interpolate};
use crate::nabd::NabdError;
use crate::pages::messages::{VoiceMaker, voice_maker};
use crate::pages::nabz;

/// nabd answers a command once said: no answer within this, it is on its
/// way.
const SAY_WAIT: Duration = Duration::from_secs(2);
/// A no-break space, between a number and its unit.
const NBSP: char = '\u{a0}';

/// The settings of the room (table `nabd_climate`); by default, those of
/// migration 0014.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RoomSettings {
    pub correction: Correction,
    /// When the correction was typed (None: the default one).
    pub corrected_at: Option<Timestamp>,
    pub alerts: bool,
    pub thresholds: Thresholds,
}

/// The settings of the room; the defaults without their row.
pub async fn room_settings(db: &Client) -> Result<RoomSettings, tokio_postgres::Error> {
    let row = db
        .query_opt(
            "SELECT temperature_offset, humidity_offset, corrected_at, alerts, too_dry, too_humid \
             FROM nabd_climate WHERE id = 1",
            &[],
        )
        .await?;
    let Some(row) = row else {
        return Ok(RoomSettings::default());
    };
    Ok(RoomSettings {
        correction: Correction::of_columns(row.try_get(0)?, row.try_get(1)?),
        corrected_at: row.try_get(2)?,
        alerts: row.try_get(3)?,
        thresholds: Thresholds {
            too_dry: row.try_get(4)?,
            too_humid: row.try_get(5)?,
        },
    })
}

/// The weather is in °F: the room too. °C when it cannot be read.
pub async fn fahrenheit(db: &Client) -> bool {
    let unit = db
        .query_opt("SELECT unit FROM nabweatherd_config WHERE id = 1", &[])
        .await
        .ok()
        .flatten()
        .and_then(|row| row.try_get::<_, i32>(0).ok());
    unit == Some(climate::FAHRENHEIT)
}

/// What the page shows of the room, from nabd-rs's answer. nabd not
/// answering: a sensor that does not answer either (the page does not say
/// "no sensor" of a rabbit whose nabd is restarting; nabz, for its part,
/// takes it for no sensor: `climate::climate_of`, nothing to keep).
pub fn climate_shown(gestalt: &Result<Value, NabdError>) -> Climate {
    match gestalt {
        Ok(gestalt) => Climate::of_gestalt(gestalt),
        Err(_) => Climate::NoReading,
    }
}

/// The symbol of the unit.
fn unit(fahrenheit: bool) -> &'static str {
    if fahrenheit { "°F" } else { "°C" }
}

/// `value` with `places` decimals, as the language writes it (a comma in
/// French), the minus sign typeset, never "-0".
fn number(lang: Lang, value: f64, places: usize) -> String {
    let scale = 10_f64.powi(i32::try_from(places).unwrap_or_default());
    let rounded = (value * scale).round() / scale;
    // -0.0 == 0.0: the sign of a value rounded to zero goes away.
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let text = format!("{rounded:.places$}").replace('-', "\u{2212}");
    match lang {
        Lang::French => text.replace('.', ","),
        Lang::English => text,
    }
}

/// A temperature in the unit of the weather: `20,4 °C`.
fn temperature(lang: Lang, celsius: f64, fahrenheit: bool) -> String {
    format!(
        "{}{NBSP}{}",
        number(lang, climate::in_unit(celsius, fahrenheit), 1),
        unit(fahrenheit)
    )
}

/// A humidity, to the point: `61 %`.
fn humidity(lang: Lang, percent: f64) -> String {
    format!("{}{NBSP}%", number(lang, percent, 0))
}

/// The measure of the Rabbit page's state, the board corrected by
/// `correction` (the table's): `20,4 °C · 61 %`, `—` without a reading, none
/// without a sensor (nor the button that has it said).
pub fn short(
    lang: Lang,
    climate: &Climate,
    correction: Correction,
    fahrenheit: bool,
) -> Option<String> {
    match climate {
        Climate::NoSensor => None,
        Climate::NoReading => Some("—".to_owned()),
        Climate::Reading(reading) => {
            let room = climate::room(reading.board, correction);
            Some(format!(
                "{} · {}",
                temperature(lang, room.temperature, fahrenheit),
                humidity(lang, room.humidity)
            ))
        }
    }
}

/// A number typed by a person: a comma or a point, a minus sign, the unit
/// after it or not. None when empty; an error when it is not a number.
fn typed_number(text: &str) -> Option<Result<f64, ()>> {
    let text = text
        .trim()
        .trim_end_matches(['°', 'C', 'c', 'F', 'f', '%', ' ', NBSP])
        .replace(',', ".")
        .replace('\u{2212}', "-");
    if text.is_empty() {
        return None;
    }
    Some(
        text.parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or(()),
    )
}

/// A period of the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Period {
    Day,
    Week,
}

impl Period {
    const ALL: [Period; 2] = [Period::Day, Period::Week];

    /// What the chart shows, up to now.
    fn span(self) -> SignedDuration {
        match self {
            Period::Day => SignedDuration::from_hours(24),
            Period::Week => SignedDuration::from_hours(7 * 24),
        }
    }

    /// Two points further apart than this are not joined (the rabbit was
    /// off): 3 minutes for the points of the minute, two quarters of an
    /// hour for the week.
    fn gap(self) -> SignedDuration {
        match self {
            Period::Day => SignedDuration::from_mins(3),
            Period::Week => SignedDuration::from_mins(30),
        }
    }

    /// Its name in the page (`period-day`).
    fn name(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Week => "week",
        }
    }

    /// Its choice (msgid).
    fn label(self) -> &'static str {
        match self {
            Period::Day => "24 hours",
            Period::Week => "7 days",
        }
    }

    /// The summary under the chart, read by screen readers (msgid).
    fn summary(self) -> &'static str {
        match self {
            Period::Day => {
                "Over 24 hours: from %(low)s to %(high)s, humidity from %(humidity_low)s to %(humidity_high)s."
            }
            Period::Week => {
                "Over 7 days: from %(low)s to %(high)s, humidity from %(humidity_low)s to %(humidity_high)s."
            }
        }
    }

    /// Its points: those of the minute for the day, the mean of each
    /// quarter of an hour for the week (`date_bin` is not in PostgreSQL
    /// 13, that of the rabbits still on Raspbian 11). The steady
    /// temperature of the board, that measured for the rows before 1.14.
    fn query(self) -> &'static str {
        match self {
            Period::Day => {
                "SELECT at, board_temperature::float8, board_humidity::float8, \
                 coalesce(board_steady_temperature, board_temperature)::float8 \
                 FROM nabd_climate_reading WHERE at > now() - interval '24 hours' ORDER BY at"
            }
            Period::Week => {
                "SELECT to_timestamp((floor(extract(epoch FROM at) / 900) * 900)::float8), \
                 avg(board_temperature)::float8, avg(board_humidity)::float8, \
                 avg(coalesce(board_steady_temperature, board_temperature))::float8 \
                 FROM nabd_climate_reading WHERE at > now() - interval '7 days' \
                 GROUP BY 1 ORDER BY 1"
            }
        }
    }
}

/// A point of the history: the board at `at`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sample {
    at: Timestamp,
    board: Board,
}

async fn history(db: &Client, period: Period) -> Result<Vec<Sample>, tokio_postgres::Error> {
    let rows = db.query(period.query(), &[]).await?;
    rows.iter()
        .map(|row| {
            Ok(Sample {
                at: row.try_get(0)?,
                board: Board {
                    steady_temperature: row.try_get(3)?,
                    ..Board::new(row.try_get(1)?, row.try_get(2)?)
                },
            })
        })
        .collect()
}

/// What the chart needs to know, besides its points.
struct Drawing<'a> {
    lang: Lang,
    period: Period,
    now: Timestamp,
    zone: &'a TimeZone,
    correction: Correction,
    thresholds: Thresholds,
    fahrenheit: bool,
}

/// A chart drawn: twice, for a wide screen and for a phone (nabz.css shows
/// one), each a whole `<svg>`, hidden from screen readers; and its summary,
/// shown under it, which says the same in words.
struct Drawn {
    wide: Html,
    narrow: Html,
    summary: String,
}

/// The frame of a chart, in the units of its viewBox: the temperature at the
/// top, the humidity below, the hours at the bottom.
#[derive(Debug)]
struct Frame {
    /// The class of its `<svg>`, for nabz.css.
    name: &'static str,
    width: f64,
    height: f64,
    /// The lines between `left` and `right`: the values in the margin on
    /// the left.
    left: f64,
    right: f64,
    temperature_top: f64,
    temperature_bottom: f64,
    humidity_top: f64,
    humidity_bottom: f64,
    axis: f64,
    /// The size of the text.
    font: f64,
    /// The hours between two ticks of the day.
    hours_apart: i8,
    /// The name of a day of the week (crate::dates::format): whole or short.
    weekday: &'static str,
}

/// A wide screen: 640 units shown 560 to 900 px wide, the text 10 to 15 px.
const WIDE: Frame = Frame {
    name: "wide",
    width: 640.0,
    height: 270.0,
    left: 52.0,
    right: 630.0,
    temperature_top: 18.0,
    temperature_bottom: 110.0,
    humidity_top: 150.0,
    humidity_bottom: 240.0,
    axis: 252.0,
    font: 11.0,
    hours_apart: 4,
    weekday: "l",
};

/// A phone (600 px wide at most): 360 units shown 300 to 560 px wide, the
/// text 12 to 15 px on a phone held upright. Fewer ticks, the days short.
const NARROW: Frame = Frame {
    name: "narrow",
    width: 360.0,
    height: 308.0,
    left: 54.0,
    right: 352.0,
    temperature_top: 24.0,
    temperature_bottom: 124.0,
    humidity_top: 160.0,
    humidity_bottom: 270.0,
    axis: 282.0,
    font: 14.0,
    hours_apart: 6,
    weekday: "D",
};

/// The share of the size of the text that a character of Overpass Mono, the
/// font of the charts, takes in width (0.6 for most monospaced fonts).
const CHARACTER_WIDTH: f64 = 0.62;

/// A tick of the axis of the time: its place, its line, its label.
#[derive(Debug, Clone, PartialEq)]
struct Tick {
    /// Where its line is.
    at: Timestamp,
    /// Where its label is (the middle of the day, for the week).
    label_at: Timestamp,
    label: String,
}

/// The ticks of the time between `start` and `end`, at the time of `zone`:
/// every few hours for the day (those of `frame`), each midnight for the
/// week (the name of the day at noon, whole or short). By the instants,
/// then shown at the hour of the zone: a change of time adds no tick and no
/// label twice.
fn ticks(
    lang: Lang,
    period: Period,
    start: Timestamp,
    end: Timestamp,
    zone: &TimeZone,
    frame: &Frame,
) -> Vec<Tick> {
    let mut ticks: Vec<Tick> = Vec::new();
    let first = start.to_zoned(zone.clone());
    match period {
        Period::Day => {
            let round = ZonedRound::new()
                .smallest(Unit::Hour)
                .mode(jiff::RoundMode::Ceil);
            let Ok(mut hour) = first.round(round) else {
                return ticks;
            };
            while hour.timestamp() <= end {
                if hour.hour() % frame.hours_apart == 0 && hour.minute() == 0 {
                    let label = crate::dates::format(lang, hour.datetime(), "H:i");
                    if ticks.last().is_none_or(|last| last.label != label) {
                        ticks.push(Tick {
                            at: hour.timestamp(),
                            label_at: hour.timestamp(),
                            label,
                        });
                    }
                }
                let Ok(next) = hour.checked_add(SignedDuration::from_hours(1)) else {
                    break;
                };
                hour = next;
            }
        }
        Period::Week => {
            let Ok(mut midnight) = first.start_of_day() else {
                return ticks;
            };
            while midnight.timestamp() <= end {
                let noon = midnight
                    .checked_add(SignedDuration::from_hours(12))
                    .map_or(midnight.timestamp(), |noon| noon.timestamp());
                if midnight.timestamp() >= start || noon >= start {
                    ticks.push(Tick {
                        at: midnight.timestamp().max(start),
                        label_at: noon,
                        label: crate::dates::format(lang, midnight.datetime(), frame.weekday),
                    });
                }
                let Ok(next) = midnight.tomorrow().and_then(|day| day.start_of_day()) else {
                    break;
                };
                midnight = next;
            }
            // The name of a day whose noon is not in sight is not shown.
            ticks.retain(|tick| tick.label_at >= start && tick.label_at <= end);
        }
    }
    ticks
}

/// The chart of `samples`, or none for fewer than two points (no line to
/// draw: the card says that the history fills up). A point dated after now
/// (kept while the clock was too far ahead) is left out.
fn draw(drawing: &Drawing, samples: &[Sample]) -> Option<Drawn> {
    let points: Vec<(Timestamp, f64, f64)> = samples
        .iter()
        .filter(|sample| sample.at <= drawing.now)
        .map(|sample| {
            let room = climate::room(sample.board, drawing.correction);
            (
                sample.at,
                climate::in_unit(room.temperature, drawing.fahrenheit),
                room.humidity,
            )
        })
        .collect();
    if points.len() < 2 {
        return None;
    }
    let lang = drawing.lang;
    let lowest = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let highest = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    let driest = points.iter().map(|p| p.2).fold(f64::INFINITY, f64::min);
    let most_humid = points.iter().map(|p| p.2).fold(f64::NEG_INFINITY, f64::max);
    // A degree of margin, an even span: three whole graduations.
    let low = lowest.floor() - 1.0;
    let mut high = highest.ceil() + 1.0;
    if (high - low) % 2.0 != 0.0 {
        high += 1.0;
    }
    let plot = Plot {
        drawing,
        points,
        low,
        high,
    };
    let summary = interpolate(
        lang.t(drawing.period.summary()),
        &[
            ("low", &number(lang, lowest, 1)),
            (
                "high",
                &format!(
                    "{}{NBSP}{}",
                    number(lang, highest, 1),
                    unit(drawing.fahrenheit)
                ),
            ),
            ("humidity_low", &number(lang, driest, 0)),
            ("humidity_high", &humidity(lang, most_humid)),
        ],
    );
    Some(Drawn {
        wide: plot.svg(&WIDE),
        narrow: plot.svg(&NARROW),
        summary,
    })
}

/// What both frames of a chart show.
struct Plot<'a> {
    drawing: &'a Drawing<'a>,
    /// Each point: its instant, its temperature (in the unit), its humidity.
    points: Vec<(Timestamp, f64, f64)>,
    /// The temperatures at the bottom and at the top of the chart.
    low: f64,
    high: f64,
}

impl Plot<'_> {
    /// The chart in `frame`: a whole `<svg>`.
    fn svg(&self, frame: &Frame) -> Html {
        let Drawing {
            lang,
            period,
            now,
            zone,
            thresholds,
            fahrenheit,
            ..
        } = *self.drawing;
        let Frame {
            name,
            width,
            height,
            left,
            right,
            font,
            ..
        } = *frame;
        let (low, high) = (self.low, self.high);
        let start = now.checked_sub(period.span()).unwrap_or(now);
        let span = period.span().as_secs_f64();
        let x = |at: Timestamp| {
            let since = at.duration_since(start).as_secs_f64().clamp(0.0, span);
            left + (right - left) * since / span
        };
        let t = |value: f64| {
            frame.temperature_bottom
                - (value - low) * (frame.temperature_bottom - frame.temperature_top) / (high - low)
        };
        let h = |value: f64| {
            frame.humidity_bottom - value * (frame.humidity_bottom - frame.humidity_top) / 100.0
        };
        let mut svg = format!(
            "<svg class=\"{name}\" viewBox=\"0 0 {width} {height}\" font-size=\"{font}\" \
             aria-hidden=\"true\" focusable=\"false\">"
        );
        let text = |svg: &mut String, class: &str, x: f64, y: f64, anchor: &str, label: &str| {
            let _ = write!(
                svg,
                "<text class=\"{class}\" x=\"{x:.1}\" y=\"{y:.1}\" text-anchor=\"{anchor}\">{}</text>",
                escape_html(label)
            );
        };
        let line = |svg: &mut String, x1: f64, x2: f64, y1: f64, y2: f64| {
            let _ = write!(
                svg,
                "<line class=\"grid\" x1=\"{x1:.1}\" x2=\"{x2:.1}\" y1=\"{y1:.1}\" y2=\"{y2:.1}\"/>"
            );
        };
        // A text centred on its line: its baseline a third of its size below.
        let centred = 0.36 * font;
        for value in [low, (low + high) / 2.0, high] {
            line(&mut svg, left, right, t(value), t(value));
            let label = format!("{}{NBSP}{}", number(lang, value, 0), unit(fahrenheit));
            text(&mut svg, "axis", 4.0, t(value) + centred, "start", &label);
        }
        // The bands beyond the thresholds of the air.
        let too_dry = f64::from(thresholds.too_dry);
        let too_humid = f64::from(thresholds.too_humid);
        let _ = write!(
            svg,
            "<rect class=\"band\" x=\"{left}\" width=\"{:.1}\" y=\"{:.1}\" height=\"{:.1}\"/>\
             <rect class=\"band\" x=\"{left}\" width=\"{:.1}\" y=\"{:.1}\" height=\"{:.1}\"/>",
            right - left,
            h(100.0),
            h(too_humid) - h(100.0),
            right - left,
            h(too_dry),
            h(0.0) - h(too_dry),
        );
        // Each threshold written on the side of its band: above the line for
        // too humid, below for too dry, never one on the other however close.
        line(&mut svg, left, right, h(too_humid), h(too_humid));
        text(
            &mut svg,
            "axis",
            4.0,
            h(too_humid) - 3.0,
            "start",
            &humidity(lang, too_humid),
        );
        line(&mut svg, left, right, h(too_dry), h(too_dry));
        text(
            &mut svg,
            "axis",
            4.0,
            h(too_dry) + font - 1.0,
            "start",
            &humidity(lang, too_dry),
        );
        text(
            &mut svg,
            "legend",
            right,
            h(100.0) + font + 1.0,
            "end",
            lang.t("too humid"),
        );
        text(
            &mut svg,
            "legend",
            right,
            h(0.0) - 3.0,
            "end",
            lang.t("too dry"),
        );
        text(
            &mut svg,
            "legend",
            left + 4.0,
            font - 1.0,
            "start",
            lang.t("Temperature"),
        );
        text(
            &mut svg,
            "legend",
            left + 4.0,
            h(100.0) - 6.0,
            "start",
            lang.t("Humidity"),
        );
        // The lines, cut where the rabbit was off.
        for (class, y) in [("t", &t as &dyn Fn(f64) -> f64), ("h", &h)] {
            let mut d = String::new();
            let mut last: Option<Timestamp> = None;
            for &(at, temperature, humidity) in &self.points {
                let value = if class == "t" { temperature } else { humidity };
                let joined = last.is_some_and(|last| at.duration_since(last) <= period.gap());
                let _ = write!(
                    d,
                    "{}{:.1} {:.1}",
                    if joined { "L" } else { "M" },
                    x(at),
                    y(value)
                );
                last = Some(at);
            }
            let _ = write!(svg, "<path class=\"{class}\" d=\"{d}\"/>");
        }
        // The right edge of the last label of the time written.
        let mut written_to = f64::NEG_INFINITY;
        for tick in ticks(lang, period, start, now, zone, frame) {
            line(
                &mut svg,
                x(tick.at),
                x(tick.at),
                frame.axis,
                frame.axis + 4.0,
            );
            // Whole in the frame, at the edges too; not on the one before
            // (the day of today, its noon just past, pushed back from the
            // edge): then left out.
            let half = tick.label.chars().count() as f64 * font * CHARACTER_WIDTH / 2.0;
            let middle = x(tick.label_at).clamp(half, (width - half).max(half));
            if middle - half < written_to + font / 2.0 {
                continue;
            }
            written_to = middle + half;
            text(
                &mut svg,
                "axis",
                middle,
                frame.axis + font + 5.0,
                "middle",
                &tick.label,
            );
        }
        svg.push_str("</svg>");
        Html(svg)
    }
}

/// A chart of the card.
struct Chart {
    name: &'static str,
    label: &'static str,
    /// None: not two points yet.
    drawn: Option<Drawn>,
}

/// The measure of now.
struct Now {
    temperature: String,
    humidity: String,
    /// The word of the air, and its style.
    word: &'static str,
    class: &'static str,
}

/// The field a refusal is about: its message is shown under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Temperature,
    Humidity,
    /// Both thresholds of the alerts.
    Thresholds,
}

/// A message of the card: a refusal, under the field it is about.
#[derive(Debug)]
struct Message {
    field: Field,
    text: String,
}

/// What a person typed, given back with a refusal.
#[derive(Default)]
struct Typed {
    temperature: String,
    humidity: String,
    too_dry: Option<String>,
    too_humid: Option<String>,
}

#[derive(Template)]
#[template(path = "nabd/climate.html")]
struct RoomCard {
    lang: Lang,
    csrf_token: String,
    /// The board has a sensor: else the card says so and nothing else.
    sensor: bool,
    /// None: no measure for 3 minutes.
    now: Option<Now>,
    /// The rabbit just started: when the measure will be right.
    warmup: Option<String>,
    charts: Vec<Chart>,
    unit: &'static str,
    /// An example of a temperature, in the unit.
    example: String,
    /// What the correction is for, and when to type it.
    correct_note: String,
    /// "Correction: −7,7 °C (default setting)".
    correction: String,
    default_correction: bool,
    alerts: bool,
    too_dry: String,
    too_humid: String,
    too_dry_range: (i16, i16),
    too_humid_range: (i16, i16),
    /// Who prepares the sentences of the alerts, when they are on and
    /// their voices not ready yet (None otherwise).
    sentence_maker: Option<VoiceMaker>,
    message: Option<Message>,
    typed: Typed,
}

impl RoomCard {
    /// The message of the refusal about `field`, if any.
    fn message_at(&self, field: Field) -> Option<&Message> {
        self.message
            .as_ref()
            .filter(|message| message.field == field)
    }

    /// The refusal is about `field`.
    fn invalid(&self, field: Field) -> bool {
        self.message_at(field).is_some()
    }
}

/// What the card shows, read from nabd and the database.
struct Facts {
    climate: Climate,
    settings: RoomSettings,
    fahrenheit: bool,
    /// The history of each period.
    history: [Vec<Sample>; 2],
    /// The alert voices of the language are prepared.
    voices_ready: bool,
    /// Who makes them.
    voice_maker: VoiceMaker,
    /// The time since the system started (s), if known.
    uptime_s: Option<u64>,
}

/// The text of the warm-up, if the reading is not settled yet: the
/// minutes left, one at least (all of them if the time since the start is
/// unknown).
fn warmup_text(lang: Lang, reading: &Reading, uptime_s: Option<u64>) -> Option<String> {
    if reading.settled {
        return None;
    }
    let left = climate::WARMUP_S.saturating_sub(uptime_s.unwrap_or_default());
    let minutes = left.div_ceil(60).max(1);
    let text = lang.ngettext(
        "The rabbit has just started: the measure will be right in about %(minutes)s minute.",
        "The rabbit has just started: the measure will be right in about %(minutes)s minutes.",
        minutes,
    );
    Some(interpolate(text, &[("minutes", &minutes.to_string())]))
}

/// "Correction: −7,7 °C (default setting)", or "(set on 12 January)".
fn correction_text(
    lang: Lang,
    settings: &RoomSettings,
    zone: &TimeZone,
    fahrenheit: bool,
) -> String {
    let correction = settings.correction;
    // A difference of temperatures: no 32 to add in °F.
    let degrees = if fahrenheit {
        correction.temperature_offset * 1.8
    } else {
        correction.temperature_offset
    };
    let signed = |value: f64| {
        let text = number(lang, value, 1);
        if value > 0.0 && text != number(lang, 0.0, 1) {
            format!("+{text}")
        } else {
            text
        }
    };
    let mut offset = format!("{}{NBSP}{}", signed(degrees), unit(fahrenheit));
    if correction.humidity_offset != 0.0 {
        offset = interpolate(
            lang.t("%(temperature)s, humidity %(points)s points"),
            &[
                ("temperature", &offset),
                ("points", &signed(correction.humidity_offset)),
            ],
        );
    }
    match settings.corrected_at {
        None => interpolate(
            lang.t("Correction: %(offset)s (default setting)"),
            &[("offset", &offset)],
        ),
        Some(at) => interpolate(
            lang.t("Correction: %(offset)s (set on %(date)s)"),
            &[
                ("offset", &offset),
                (
                    "date",
                    &crate::dates::format(lang, at.to_zoned(zone.clone()).datetime(), "j F"),
                ),
            ],
        ),
    }
}

impl RoomCard {
    fn of(
        lang: Lang,
        csrf_token: String,
        facts: &Facts,
        now: Timestamp,
        zone: &TimeZone,
        message: Option<Message>,
        typed: Typed,
    ) -> RoomCard {
        let settings = &facts.settings;
        let fahrenheit = facts.fahrenheit;
        let reading = facts.climate.reading();
        let shown_now = reading.map(|reading| {
            let room = climate::room(reading.board, settings.correction);
            let (word, class) = match Air::of(room.humidity, settings.thresholds) {
                Air::Dry => ("Dry air", "warn"),
                Air::Pleasant => ("Pleasant air", "ok"),
                Air::Humid => ("Humid air", "warn"),
            };
            Now {
                temperature: temperature(lang, room.temperature, fahrenheit),
                humidity: humidity(lang, room.humidity),
                word: lang.t(word),
                class,
            }
        });
        let warmup_minutes = (climate::WARMUP_S / 60).to_string();
        let charts = Period::ALL
            .iter()
            .zip(&facts.history)
            .map(|(&period, samples)| Chart {
                name: period.name(),
                label: lang.t(period.label()),
                drawn: draw(
                    &Drawing {
                        lang,
                        period,
                        now,
                        zone,
                        correction: settings.correction,
                        thresholds: settings.thresholds,
                        fahrenheit,
                    },
                    samples,
                ),
            })
            .collect();
        RoomCard {
            lang,
            csrf_token,
            sensor: facts.climate != Climate::NoSensor,
            now: shown_now,
            warmup: reading.and_then(|reading| warmup_text(lang, reading, facts.uptime_s)),
            charts,
            unit: unit(fahrenheit),
            example: number(
                lang,
                if fahrenheit { 67.0 } else { 19.5 },
                if fahrenheit { 0 } else { 1 },
            ),
            correct_note: interpolate(
                lang.t("The rabbit warms the air around it: its measure is already corrected. To be more accurate, wait until it has been on for %(minutes)s minutes, then type the temperature shown by a thermometer of the room."),
                &[("minutes", &warmup_minutes)],
            ),
            correction: correction_text(lang, settings, zone, fahrenheit),
            default_correction: settings.corrected_at.is_none()
                && settings.correction == Correction::default(),
            alerts: settings.alerts,
            too_dry: typed
                .too_dry
                .clone()
                .unwrap_or_else(|| settings.thresholds.too_dry.to_string()),
            too_humid: typed
                .too_humid
                .clone()
                .unwrap_or_else(|| settings.thresholds.too_humid.to_string()),
            too_dry_range: (*TOO_DRY_RANGE.start(), *TOO_DRY_RANGE.end()),
            too_humid_range: (*TOO_HUMID_RANGE.start(), *TOO_HUMID_RANGE.end()),
            sentence_maker: (settings.alerts && !facts.voices_ready).then_some(facts.voice_maker),
            message,
            typed,
        }
    }
}

/// Everything the card shows.
async fn facts(app: &App, db: &Client, locale: &str) -> Result<Facts, AppError> {
    let climate = climate_shown(&nabz::gestalt(app).await);
    let settings = room_settings(db).await?;
    let fahrenheit = fahrenheit(db).await;
    let history = if climate == Climate::NoSensor {
        [Vec::new(), Vec::new()]
    } else {
        [
            history(db, Period::Day).await?,
            history(db, Period::Week).await?,
        ]
    };
    Ok(Facts {
        climate,
        settings,
        fahrenheit,
        history,
        voices_ready: nabvoices::all_ready(
            &app.voices_dir(),
            &climate::alerts(nabvoices::is_french(locale)),
            Tone::Normal,
        ),
        voice_maker: voice_maker(app, db).await?,
        uptime_s: uptime_s(),
    })
}

/// The time since the system started (s), if known.
fn uptime_s() -> Option<u64> {
    nabclient::system_uptime().map(|uptime| uptime.as_secs())
}

async fn render(
    app: &App,
    session: &Session,
    message: Option<Message>,
    typed: Typed,
) -> Result<Response, AppError> {
    let card = app.card(session).await?;
    let facts = {
        let db = app.db.client().await?;
        facts(app, &db, &card.locale).await?
    };
    let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
    let room = RoomCard::of(
        card.lang,
        card.csrf_token,
        &facts,
        Timestamp::now(),
        &zone,
        message,
        typed,
    );
    html(&room, &card.locale)
}

/// GET: the card.
pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, Typed::default()).await
}

/// Why a correction is refused, in the words of the page, and the field
/// it is about. "Too far" quotes the measure shown under "Now": the board
/// corrected by `current`.
fn refusal_message(
    lang: Lang,
    refusal: Refusal,
    board: Board,
    current: Correction,
    fahrenheit: bool,
) -> Message {
    let (field, text) = match refusal {
        Refusal::NoTemperature => (
            Field::Temperature,
            lang.t("Type the temperature that your thermometer shows.").to_owned(),
        ),
        Refusal::TemperatureTooFar => (
            Field::Temperature,
            interpolate(
                lang.t("This temperature is too far from the one the rabbit measures (%(room)s). Check the figure you typed."),
                &[(
                    "room",
                    &temperature(lang, climate::room(board, current).temperature, fahrenheit),
                )],
            ),
        ),
        Refusal::HumidityOutOfRange => (
            Field::Humidity,
            interpolate(
                lang.t("Type a humidity between %(low)s and %(high)s %."),
                &[
                    ("low", &number(lang, *REFERENCE_HUMIDITY.start(), 0)),
                    ("high", &number(lang, *REFERENCE_HUMIDITY.end(), 0)),
                ],
            ),
        ),
        Refusal::HumidityTooFar => (
            Field::Humidity,
            lang.t("This humidity is too far from the rabbit's measure. Check the figure.")
                .to_owned(),
        ),
        Refusal::HumidityWithoutTemperature => (
            Field::Temperature,
            lang.t("Type the temperature too: the humidity is corrected with it.")
                .to_owned(),
        ),
    };
    Message { field, text }
}

/// The correction that a form asks: the temperature (in the unit of the
/// weather) and the humidity that a thermometer shows, the board measured
/// now and settled (the system up for `uptime_s`). The refusal in the words
/// of the page.
fn asked_correction(
    lang: Lang,
    form: &HashMap<String, String>,
    reading: Option<&Reading>,
    current: Correction,
    fahrenheit: bool,
    uptime_s: Option<u64>,
) -> Result<Correction, Message> {
    let field = |name: &str| typed_number(form.get(name).map_or("", String::as_str));
    let not_a_number = |field| Message {
        field,
        text: interpolate(
            lang.t("Type a number, such as %(example)s."),
            &[("example", &number(lang, 19.5, 1))],
        ),
    };
    let temperature = field("temperature")
        .transpose()
        .map_err(|()| not_a_number(Field::Temperature))?
        .map(|value| climate::from_unit(value, fahrenheit));
    let humidity = field("humidity")
        .transpose()
        .map_err(|()| not_a_number(Field::Humidity))?;
    let Some(reading) = reading else {
        return Err(Message {
            field: Field::Temperature,
            text: lang
                .t("The sensor does not answer: the correction needs a measure. Try again in a minute.")
                .to_owned(),
        });
    };
    // The board still warms up: a correction typed now would be wrong once
    // it is warm.
    if let Some(warmup) = warmup_text(lang, reading, uptime_s) {
        return Err(Message {
            field: Field::Temperature,
            text: format!("{warmup} {}", lang.t("Type the temperature then.")),
        });
    }
    climate::correction_from_reference(reading.board, temperature, humidity, current)
        .map_err(|refusal| refusal_message(lang, refusal, reading.board, current, fahrenheit))
}

/// The thresholds that a form asks, if they hold together.
fn asked_thresholds(form: &HashMap<String, String>) -> Option<Thresholds> {
    let field = |name: &str| form.get(name)?.trim().parse::<i16>().ok();
    let thresholds = Thresholds {
        too_dry: field("too_dry")?,
        too_humid: field("too_humid")?,
    };
    thresholds.valid().then_some(thresholds)
}

/// Saves `correction` (None: back to the default), then nabd-rs reads it
/// again.
async fn save_correction(
    app: &App,
    db: &Client,
    correction: Option<Correction>,
) -> Result<(), AppError> {
    // `real` columns; the offsets are tenths, well within.
    #[allow(clippy::cast_possible_truncation)]
    let real = |value: f64| value as f32;
    let offset = correction.map(|c| real(c.temperature_offset));
    let humidity_offset = correction.map(|c| real(c.humidity_offset));
    db.execute(
        "INSERT INTO nabd_climate (id, temperature_offset, humidity_offset, corrected_at) \
         VALUES (1, $1, $2, CASE WHEN $1::real IS NULL THEN NULL ELSE now() END) \
         ON CONFLICT (id) DO UPDATE SET temperature_offset = EXCLUDED.temperature_offset, \
         humidity_offset = EXCLUDED.humidity_offset, corrected_at = EXCLUDED.corrected_at",
        &[&offset, &humidity_offset],
    )
    .await?;
    app.nabd.config_update("climate").await;
    Ok(())
}

/// POST: `action=correct` (the fields `temperature` and `humidity`),
/// `reset` (back to the default correction) or `alerts` (the fields
/// `alerts`, `too_dry`, `too_humid`). A refusal comes back in the card,
/// with what was typed.
pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let lang = page_lang(&app).await;
    let db = app.db.client().await?;
    let refused = |message: Message, typed: Typed| (Some(message), typed);
    let (message, typed) = match form.get("action").map(String::as_str) {
        Some("correct") => {
            let settings = room_settings(&db).await?;
            let fahrenheit = fahrenheit(&db).await;
            let climate = climate_shown(&nabz::gestalt(&app).await);
            match asked_correction(
                lang,
                &form,
                climate.reading(),
                settings.correction,
                fahrenheit,
                uptime_s(),
            ) {
                Ok(correction) => {
                    save_correction(&app, &db, Some(correction)).await?;
                    (None, Typed::default())
                }
                Err(message) => refused(
                    message,
                    Typed {
                        temperature: form.get("temperature").cloned().unwrap_or_default(),
                        humidity: form.get("humidity").cloned().unwrap_or_default(),
                        ..Typed::default()
                    },
                ),
            }
        }
        Some("reset") => {
            save_correction(&app, &db, None).await?;
            (None, Typed::default())
        }
        Some("alerts") => {
            let on = form.get("alerts").is_some_and(|on| on == "true");
            match asked_thresholds(&form) {
                Some(thresholds) => {
                    db.execute(
                        "INSERT INTO nabd_climate (id, alerts, too_dry, too_humid) \
                         VALUES (1, $1, $2, $3) ON CONFLICT (id) DO UPDATE SET \
                         alerts = EXCLUDED.alerts, too_dry = EXCLUDED.too_dry, \
                         too_humid = EXCLUDED.too_humid",
                        &[&on, &thresholds.too_dry, &thresholds.too_humid],
                    )
                    .await?;
                    (None, Typed::default())
                }
                None => refused(
                    Message {
                        field: Field::Thresholds,
                        text: interpolate(
                            lang.t("These thresholds do not work. Too dry: between %(dry_low)s and %(dry_high)s %. Too humid: between %(humid_low)s and %(humid_high)s %. Keep at least %(gap)s % between them."),
                            &[
                                ("dry_low", &TOO_DRY_RANGE.start().to_string()),
                                ("dry_high", &TOO_DRY_RANGE.end().to_string()),
                                ("humid_low", &TOO_HUMID_RANGE.start().to_string()),
                                ("humid_high", &TOO_HUMID_RANGE.end().to_string()),
                                ("gap", &climate::THRESHOLD_GAP.to_string()),
                            ],
                        ),
                    },
                    Typed {
                        too_dry: form.get("too_dry").cloned(),
                        too_humid: form.get("too_humid").cloned(),
                        ..Typed::default()
                    },
                ),
            }
        }
        _ => {
            return Ok(json_error(
                StatusCode::BAD_REQUEST,
                "action: correct, reset or alerts",
            ));
        }
    };
    drop(db);
    render(&app, &session, message, typed).await
}

/// PUT: the rabbit tells the temperature of the room now, then the word of
/// the air if its voice is ready (as the action `climate`, nabz's
/// `actions::say_climate`: `climate::announcement`). Refused while it
/// sleeps, or without a measure.
pub async fn say_now(State(app): State<Arc<App>>) -> Result<Response, AppError> {
    if let Some(refused) = refused_asleep(&app).await {
        return Ok(refused);
    }
    let lang = page_lang(&app).await;
    let climate = climate_shown(&nabz::gestalt(&app).await);
    let Some(reading) = climate.reading() else {
        return Ok(json_error(
            StatusCode::CONFLICT,
            lang.t("The sensor does not answer: the rabbit cannot tell the temperature now."),
        ));
    };
    let locale = app.locale().await?;
    let (settings, fahrenheit) = {
        let db = app.db.client().await?;
        (room_settings(&db).await?, fahrenheit(&db).await)
    };
    let speech = Speech {
        french: nabvoices::is_french(&locale),
        fahrenheit,
    };
    let folder = app.voices_dir();
    let expiration = Timestamp::now()
        .checked_add(SignedDuration::from_mins(climate::SAID_WITHIN_MINUTES))
        .unwrap_or_else(|_| Timestamp::now())
        .to_string();
    let packet = climate::announcement(
        reading.board,
        settings.correction,
        settings.thresholds,
        speech,
        |text| nabvoices::ready(&folder, text, Tone::Normal),
        &expiration,
    );
    Ok(play_now(&app, packet, SAY_WAIT, serde_json::json!({}), Sound::Other).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{TestApp, body_json, body_text};
    use crate::nabd::tests::scripted_nabd;
    use serde_json::json;

    /// A board measured now, settled.
    fn reading(temperature: f64, humidity: f64) -> Reading {
        Reading::new(
            Board::new(temperature, humidity),
            Correction::default(),
            true,
            20,
        )
    }

    fn facts(climate: Climate, history: [Vec<Sample>; 2]) -> Facts {
        Facts {
            climate,
            settings: RoomSettings::default(),
            fahrenheit: false,
            history,
            voices_ready: true,
            voice_maker: VoiceMaker::Server,
            uptime_s: Some(3600),
        }
    }

    fn card(lang: Lang, facts: &Facts) -> anyhow::Result<String> {
        let now: Timestamp = "2026-12-26T12:00:00Z".parse()?;
        let zone = TimeZone::get("Europe/Paris")?;
        Ok(RoomCard::of(lang, "t".into(), facts, now, &zone, None, Typed::default()).render()?)
    }

    /// One sample a minute from `from`, `count` of them.
    fn minutes(from: Timestamp, count: i64) -> Vec<Sample> {
        (0..count)
            .filter_map(|minute| from.checked_add(SignedDuration::from_mins(minute)).ok())
            .map(|at| Sample {
                at,
                board: Board::new(28.0, 40.0),
            })
            .collect()
    }

    #[test]
    fn offset_accepts_comma() {
        assert_eq!(typed_number("19,5"), Some(Ok(19.5)));
        assert_eq!(typed_number(" 19.5 "), Some(Ok(19.5)));
        assert_eq!(typed_number("19,5 °C"), Some(Ok(19.5)));
        assert_eq!(typed_number("\u{2212}2,5"), Some(Ok(-2.5)));
        assert_eq!(typed_number("55 %"), Some(Ok(55.0)));
        assert_eq!(typed_number(""), None);
        assert_eq!(typed_number("  "), None);
        assert_eq!(typed_number("vingt"), Some(Err(())));
        assert_eq!(typed_number("inf"), Some(Err(())));
        assert_eq!(typed_number("19,5,2"), Some(Err(())));
        // The board at 30.4 °C, the thermometer at 22,7: −7.7.
        let board = reading(30.4, 35.0);
        let form = |pairs: &[(&str, &str)]| -> HashMap<String, String> {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect()
        };
        let asked = |pairs: &[(&str, &str)], fahrenheit: bool| {
            asked_correction(
                Lang::French,
                &form(pairs),
                Some(&board),
                Correction::default(),
                fahrenheit,
                Some(climate::WARMUP_S),
            )
            .map_err(|message| (message.field, message.text))
        };
        let correction = asked(&[("temperature", "22,7")], false);
        assert!(
            correction
                .as_ref()
                .is_ok_and(|c| (c.temperature_offset + 7.7).abs() < 1e-9),
            "{correction:?}"
        );
        // 72.86 °F is 22.7 °C.
        let correction = asked(&[("temperature", "72,86")], true);
        assert!(
            correction
                .as_ref()
                .is_ok_and(|c| (c.temperature_offset + 7.7).abs() < 1e-9),
            "{correction:?}"
        );
        let temperature = |text: &str| Err((Field::Temperature, text.to_owned()));
        assert_eq!(
            asked(&[("temperature", "")], false),
            temperature("Tapez la température qu'indique votre thermomètre.")
        );
        assert_eq!(
            asked(&[("temperature", "deux")], false),
            temperature("Tapez un nombre, comme 19,5.")
        );
        // The measure shown under "Now": 30.4 − 7.7.
        assert_eq!(
            asked(&[("temperature", "40")], false),
            temperature(
                "Cette température est trop loin de celle que mesure le lapin (22,7\u{a0}°C). Vérifiez le chiffre tapé."
            )
        );
        assert_eq!(
            asked(&[("humidity", "50")], false),
            temperature("Tapez aussi la température : l'humidité se corrige avec elle.")
        );
        assert_eq!(
            asked(&[("temperature", "22,7"), ("humidity", "99")], false),
            Err((
                Field::Humidity,
                "Tapez une humidité entre 5 et 95 %.".to_owned()
            ))
        );
        assert_eq!(
            asked(&[("temperature", "22,7"), ("humidity", "x")], false),
            Err((Field::Humidity, "Tapez un nombre, comme 19,5.".to_owned()))
        );
        // No measure now: nothing to correct from.
        let without = asked_correction(
            Lang::English,
            &form(&[("temperature", "20")]),
            None,
            Correction::default(),
            false,
            None,
        );
        assert!(without.is_err_and(|message| message.text.contains("needs a measure")));
    }

    /// The board still warms up: no correction, the minutes left said.
    #[test]
    fn correction_refused_during_warmup() {
        let mut warming = reading(30.4, 35.0);
        warming.settled = false;
        let form = HashMap::from([("temperature".to_owned(), "22,7".to_owned())]);
        let refused = asked_correction(
            Lang::French,
            &form,
            Some(&warming),
            Correction::default(),
            false,
            Some(climate::WARMUP_S - 20 * 60),
        );
        assert!(
            refused.as_ref().is_err_and(|message| message.field == Field::Temperature
                && message.text
                    == "Le lapin vient de démarrer : la mesure sera juste dans 20 minutes environ. Tapez la température à ce moment-là."),
            "{refused:?}"
        );
    }

    #[test]
    fn numbers_as_the_language_writes_them() {
        assert_eq!(number(Lang::French, -7.7, 1), "\u{2212}7,7");
        assert_eq!(number(Lang::English, -7.7, 1), "\u{2212}7.7");
        assert_eq!(number(Lang::English, -0.04, 1), "0.0");
        assert_eq!(number(Lang::French, 61.4, 0), "61");
        let climate = Climate::Reading(reading(28.1, 38.45));
        assert_eq!(
            short(Lang::French, &climate, Correction::default(), false).as_deref(),
            Some("20,4\u{a0}°C · 61\u{a0}%")
        );
        assert_eq!(
            short(Lang::English, &climate, Correction::default(), true).as_deref(),
            Some("68.7\u{a0}°F · 61\u{a0}%")
        );
        assert_eq!(
            short(
                Lang::French,
                &Climate::NoReading,
                Correction::default(),
                false
            )
            .as_deref(),
            Some("—")
        );
        assert_eq!(
            short(
                Lang::French,
                &Climate::NoSensor,
                Correction::default(),
                false
            ),
            None
        );
        // The correction of the table, not that of gestalt.
        let told = Climate::Reading(Reading::new(
            Board::new(28.1, 38.45),
            Correction {
                temperature_offset: -15.0,
                humidity_offset: 0.0,
            },
            true,
            3,
        ));
        assert_eq!(
            short(Lang::French, &told, Correction::default(), false).as_deref(),
            Some("20,4\u{a0}°C · 61\u{a0}%")
        );
    }

    #[test]
    fn correction_said() -> anyhow::Result<()> {
        let zone = TimeZone::get("Europe/Paris")?;
        let mut settings = RoomSettings::default();
        assert_eq!(
            correction_text(Lang::French, &settings, &zone, false),
            "Correction : \u{2212}7,7\u{a0}°C (réglage d'origine)"
        );
        settings.correction = Correction {
            temperature_offset: 1.2,
            humidity_offset: -10.3,
        };
        settings.corrected_at = Some("2027-01-12T10:00:00Z".parse()?);
        assert_eq!(
            correction_text(Lang::French, &settings, &zone, false),
            "Correction : +1,2\u{a0}°C, humidité \u{2212}10,3 points (réglée le 12 janvier)"
        );
        // A difference of temperatures in °F: 1.8 times, no 32.
        assert!(
            correction_text(Lang::English, &settings, &zone, true)
                .starts_with("Correction: +2.2\u{a0}°F")
        );
        Ok(())
    }

    #[test]
    fn thresholds_of_the_form() {
        let form = |dry: &str, humid: &str| {
            HashMap::from([
                ("too_dry".to_owned(), dry.to_owned()),
                ("too_humid".to_owned(), humid.to_owned()),
            ])
        };
        assert_eq!(
            asked_thresholds(&form("30", " 70 ")),
            Some(Thresholds {
                too_dry: 30,
                too_humid: 70
            })
        );
        assert_eq!(asked_thresholds(&form("50", "55")), None);
        assert_eq!(asked_thresholds(&form("5", "70")), None);
        assert_eq!(asked_thresholds(&form("30", "95")), None);
        assert_eq!(asked_thresholds(&form("trente", "70")), None);
        assert_eq!(asked_thresholds(&HashMap::new()), None);
    }

    /// The rabbit off for 2 hours: the line is cut there, and only there.
    #[test]
    fn gap_breaks_line() -> anyhow::Result<()> {
        let now: Timestamp = "2026-12-26T12:00:00Z".parse()?;
        let morning: Timestamp = "2026-12-26T06:00:00Z".parse()?;
        let after: Timestamp = "2026-12-26T08:10:00Z".parse()?;
        let mut samples = minutes(morning, 10);
        samples.extend(minutes(after, 10));
        let zone = TimeZone::get("Europe/Paris")?;
        let drawing = Drawing {
            lang: Lang::French,
            period: Period::Day,
            now,
            zone: &zone,
            correction: Correction::default(),
            thresholds: Thresholds::default(),
            fahrenheit: false,
        };
        let drawn = draw(&drawing, &samples).ok_or_else(|| anyhow::anyhow!("no chart"))?;
        for svg in [&drawn.wide.0, &drawn.narrow.0] {
            let path = |class: &str| -> anyhow::Result<String> {
                let start = format!("<path class=\"{class}\" d=\"");
                let rest = svg
                    .split_once(&start)
                    .map(|(_, rest)| rest)
                    .ok_or_else(|| anyhow::anyhow!("no path {class}"))?;
                Ok(rest.split('"').next().unwrap_or_default().to_owned())
            };
            for class in ["t", "h"] {
                let d = path(class)?;
                assert_eq!(d.matches('M').count(), 2, "{d}");
                assert_eq!(d.matches('L').count(), 18, "{d}");
            }
        }
        let room = climate::room(samples[0].board, Correction::default());
        let t = number(Lang::French, room.temperature, 1);
        let h = number(Lang::French, room.humidity, 0);
        assert_eq!(
            drawn.summary,
            format!("Sur 24 heures : de {t} à {t}\u{a0}°C, humidité de {h} à {h}\u{a0}%.")
        );
        Ok(())
    }

    /// The night of the change of time in October (Paris, 03:00 summer
    /// time is 02:00 winter time): the hours of the axis are those of the
    /// clock, each once, in order.
    #[test]
    fn dst_fall_back_axis() -> anyhow::Result<()> {
        let zone = TimeZone::get("Europe/Paris")?;
        let end: Timestamp = "2026-10-25T12:00:00Z".parse()?;
        let start = end.checked_sub(Period::Day.span())?;
        let day = ticks(Lang::French, Period::Day, start, end, &zone, &WIDE);
        let labels: Vec<&str> = day.iter().map(|tick| tick.label.as_str()).collect();
        assert_eq!(
            labels,
            ["16:00", "20:00", "00:00", "04:00", "08:00", "12:00"]
        );
        assert!(day.windows(2).all(|pair| pair[0].at < pair[1].at));
        // The night of the change lasts 5 hours from 00:00 to 04:00.
        assert_eq!(
            day[3].at.duration_since(day[2].at),
            SignedDuration::from_hours(5)
        );
        let start = end.checked_sub(Period::Week.span())?;
        let week = ticks(Lang::French, Period::Week, start, end, &zone, &WIDE);
        let names: Vec<&str> = week.iter().map(|tick| tick.label.as_str()).collect();
        assert_eq!(
            names,
            [
                "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"
            ]
        );
        assert!(week.windows(2).all(|pair| pair[0].at < pair[1].at));
        // On a phone: every six hours, the days short.
        let start = end.checked_sub(Period::Day.span())?;
        let day = ticks(Lang::French, Period::Day, start, end, &zone, &NARROW);
        let labels: Vec<&str> = day.iter().map(|tick| tick.label.as_str()).collect();
        assert_eq!(labels, ["18:00", "00:00", "06:00", "12:00"]);
        let start = end.checked_sub(Period::Week.span())?;
        let week = ticks(Lang::French, Period::Week, start, end, &zone, &NARROW);
        let names: Vec<&str> = week.iter().map(|tick| tick.label.as_str()).collect();
        assert_eq!(
            names,
            ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."]
        );
        Ok(())
    }

    /// The texts of a chart, in each frame: (x, y, text).
    fn texts(svg: &str) -> Vec<(f64, f64, String)> {
        svg.split("<text ")
            .skip(1)
            .filter_map(|text| {
                let attribute = |name: &str| -> Option<f64> {
                    let (_, rest) = text.split_once(&format!(" {name}=\""))?;
                    rest.split('"').next()?.parse().ok()
                };
                let (_, rest) = text.split_once('>')?;
                let (label, _) = rest.split_once("</text>")?;
                Some((attribute("x")?, attribute("y")?, label.to_owned()))
            })
            .collect()
    }

    /// The thresholds 10 points apart (the least): their labels do not
    /// overlap, in either frame; every label of the time is whole in its
    /// frame, the last one at the right edge too; the text of the phone is
    /// bigger than that of the wide screen once shown (360 units in 340 px
    /// against 640 in 900 px).
    #[test]
    fn frames_readable() -> anyhow::Result<()> {
        let now: Timestamp = "2026-12-26T12:00:00Z".parse()?;
        let zone = TimeZone::get("Europe/Paris")?;
        let drawing = Drawing {
            lang: Lang::French,
            period: Period::Day,
            now,
            zone: &zone,
            correction: Correction::default(),
            thresholds: Thresholds {
                too_dry: 50,
                too_humid: 60,
            },
            fahrenheit: false,
        };
        let day = draw(&drawing, &minutes("2026-12-26T10:00:00Z".parse()?, 120))
            .ok_or_else(|| anyhow::anyhow!("no chart"))?;
        // Saturday 13:00 in Paris: its noon at the right edge.
        let week = Drawing {
            period: Period::Week,
            ..drawing
        };
        let week = draw(&week, &minutes("2026-12-20T10:00:00Z".parse()?, 120))
            .ok_or_else(|| anyhow::anyhow!("no chart"))?;
        for (frame, svg) in [
            (&WIDE, &day.wide.0),
            (&NARROW, &day.narrow.0),
            (&WIDE, &week.wide.0),
            (&NARROW, &week.narrow.0),
        ] {
            assert!(
                svg.starts_with(&format!(
                    "<svg class=\"{}\" viewBox=\"0 0 {} {}\" font-size=\"{}\" aria-hidden=\"true\"",
                    frame.name, frame.width, frame.height, frame.font
                )),
                "{svg}"
            );
            let texts = texts(svg);
            let at = |label: &str| {
                texts
                    .iter()
                    .find(|text| text.2 == label)
                    .map(|text| text.1)
                    .ok_or_else(|| anyhow::anyhow!("no {label} in {svg}"))
            };
            // The baselines: one text size apart at least.
            assert!(at("50\u{a0}%")? - at("60\u{a0}%")? >= frame.font, "{svg}");
            // The labels of the time: on the line under the axis.
            let below = frame.axis + frame.font + 5.0;
            let times: Vec<&(f64, f64, String)> = texts
                .iter()
                .filter(|text| (text.1 - below).abs() < 0.1)
                .collect();
            assert!(times.len() >= 4, "{svg}");
            let mut before = f64::NEG_INFINITY;
            for (x, _, label) in times {
                let half = label.chars().count() as f64 * frame.font * CHARACTER_WIDTH / 2.0;
                assert!(
                    *x - half >= 0.0 && *x + half <= frame.width,
                    "{label} at {x}"
                );
                // Half a character of space between two at least.
                assert!(
                    *x - half >= before + frame.font / 2.0,
                    "{label} at {x} on the one before: {svg}"
                );
                before = *x + half;
            }
        }
        Ok(())
    }

    /// No history, or a single measure: no chart, the card says that it
    /// fills up.
    #[test]
    fn history_empty_and_single() -> anyhow::Result<()> {
        let now: Timestamp = "2026-12-26T12:00:00Z".parse()?;
        let zone = TimeZone::get("Europe/Paris")?;
        let drawing = Drawing {
            lang: Lang::French,
            period: Period::Day,
            now,
            zone: &zone,
            correction: Correction::default(),
            thresholds: Thresholds::default(),
            fahrenheit: false,
        };
        assert!(draw(&drawing, &[]).is_none());
        let one = minutes("2026-12-26T11:00:00Z".parse()?, 1);
        assert!(draw(&drawing, &one).is_none());
        // A second point dated after now: left out.
        let mut ahead = one.clone();
        ahead.extend(minutes("2026-12-26T12:01:00Z".parse()?, 1));
        assert!(draw(&drawing, &ahead).is_none());
        let page = card(
            Lang::French,
            &facts(Climate::Reading(reading(28.1, 38.45)), [one, Vec::new()]),
        )?;
        assert_eq!(
            page.matches("L&#39;historique se remplit au fil des heures.")
                .count(),
            2,
            "{page}"
        );
        assert!(!page.contains("<svg"), "{page}");
        Ok(())
    }

    /// The charts, each drawn twice and hidden from screen readers: they
    /// read the summary once. Each chart has its title (shown without
    /// :has), and the choice of the period is kept by nabz.js (data-view).
    #[test]
    fn charts_read_once() -> anyhow::Result<()> {
        let day = minutes("2026-12-26T10:00:00Z".parse()?, 120);
        let page = card(
            Lang::French,
            &facts(Climate::Reading(reading(28.1, 38.45)), [day, Vec::new()]),
        )?;
        assert_eq!(page.matches("<svg ").count(), 2, "{page}");
        assert_eq!(
            page.matches(" aria-hidden=\"true\" focusable=\"false\">")
                .count(),
            2,
            "{page}"
        );
        assert!(!page.contains("role=\"img\""), "{page}");
        assert!(!page.contains("aria-labelledby"), "{page}");
        assert_eq!(page.matches("Sur 24 heures : de ").count(), 1, "{page}");
        assert!(
            page.contains("<p class=\"chart-title\">24 heures</p>"),
            "{page}"
        );
        assert!(
            page.contains("<p class=\"chart-title\">7 jours</p>"),
            "{page}"
        );
        assert_eq!(page.matches(" data-view").count(), 2, "{page}");
        Ok(())
    }

    /// No sensor: one line, nothing else (no measure, no form).
    #[test]
    fn page_without_sensor() -> anyhow::Result<()> {
        let page = card(
            Lang::French,
            &facts(Climate::NoSensor, [Vec::new(), Vec::new()]),
        )?;
        assert!(
            page.contains("La carte de ce lapin n&#39;a pas de capteur de température."),
            "{page}"
        );
        assert!(!page.contains("<form"), "{page}");
        assert!(!page.contains("Maintenant"), "{page}");
        Ok(())
    }

    /// A sensor that does not answer; a reading not settled yet; the air
    /// too dry with its voices not prepared.
    #[test]
    fn states_of_the_card() -> anyhow::Result<()> {
        let page = card(
            Lang::French,
            &facts(Climate::NoReading, [Vec::new(), Vec::new()]),
        )?;
        assert!(
            page.contains("Le capteur ne répond pas. Le lapin réessaie chaque minute."),
            "{page}"
        );
        let mut warming = reading(28.1, 38.45);
        warming.settled = false;
        let mut shown = facts(Climate::Reading(warming), [Vec::new(), Vec::new()]);
        shown.uptime_s = Some(climate::WARMUP_S - 35 * 60 + 10);
        let page = card(Lang::French, &shown)?;
        assert!(
            page.contains("la mesure sera juste dans 35 minutes environ."),
            "{page}"
        );
        shown.uptime_s = Some(climate::WARMUP_S - 30);
        let page = card(Lang::French, &shown)?;
        assert!(page.contains("dans 1 minute environ."), "{page}");
        assert!(page.contains("20,4\u{a0}°C"), "{page}");
        assert!(page.contains("Air agréable"), "{page}");
        shown.settings.alerts = true;
        shown.voices_ready = false;
        shown.settings.thresholds.too_dry = 62;
        shown.settings.thresholds.too_humid = 80;
        let page = card(Lang::French, &shown)?;
        assert!(page.contains("Air sec"), "{page}");
        assert!(page.contains("Le lapin prépare sa phrase."), "{page}");
        shown.voice_maker = VoiceMaker::Rabbit;
        let page = card(Lang::French, &shown)?;
        assert!(
            page.contains("Le lapin prépare sa phrase lui-même, la nuit."),
            "{page}"
        );
        shown.voice_maker = VoiceMaker::Nobody(crate::pages::messages::Waiting::Missing);
        let page = card(Lang::French, &shown)?;
        assert!(
            page.contains("Voix du lapin : pas encore téléchargée"),
            "{page}"
        );
        shown.fahrenheit = true;
        let page = card(Lang::English, &shown)?;
        assert!(page.contains("68.7\u{a0}°F"), "{page}");
        Ok(())
    }

    /// A gestalt of nabd-rs with the board at 30.4 °C and 35 %, corrected
    /// by −15 °C: nabd-rs not told yet of the correction of the table. The
    /// page follows the table.
    fn gestalt_answer(packet: &Value) -> Vec<Value> {
        let told = Correction {
            temperature_offset: -15.0,
            humidity_offset: 0.0,
        };
        let board = reading(30.4, 35.0).board;
        let reading = Climate::Reading(Reading::new(board, told, true, 20)).to_json();
        vec![json!({
            "type": "response", "status": "ok", "state": "idle",
            "request_id": packet["request_id"],
            "hardware": {"climate": reading},
        })]
    }

    /// The card with the database: corrected with a comma, refused too
    /// far, back to the default; the alerts saved, refused crossed; nabd
    /// told of each correction.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn card_postgres() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", gestalt_answer).await?;
        let test = TestApp::with_database(move |settings| settings.nabd = address).await?;
        let db = test.app.db.client().await?;
        let page = body_text(test.get("/nabd/climate").await?).await?;
        assert!(page.contains("réglage d&#39;origine"), "{page}");
        assert!(
            page.contains(" disabled>Revenir au réglage d&#39;origine</button>"),
            "{page}"
        );
        let page = body_text(
            test.post_form(
                "/nabd/climate",
                &[("action", "correct"), ("temperature", "22,7")],
            )
            .await?,
        )
        .await?;
        assert!(page.contains("réglée le"), "{page}");
        assert!(page.contains("22,7\u{a0}°C"), "{page}");
        let settings = room_settings(&db).await?;
        assert!((settings.correction.temperature_offset + 7.7).abs() < 1e-6);
        assert!(settings.corrected_at.is_some());
        let mut told = false;
        while let Ok(packet) = packets.try_recv() {
            told |= packet["type"] == "config-update" && packet["slot"] == "climate";
        }
        assert!(told);
        let page = body_text(
            test.post_form(
                "/nabd/climate",
                &[("action", "correct"), ("temperature", "60")],
            )
            .await?,
        )
        .await?;
        // Under the field, which says it.
        assert!(
            page.contains(
                "id=\"room-temperature-error\" data-card-message>Cette température est trop loin"
            ),
            "{page}"
        );
        assert!(page.contains("value=\"60\""), "{page}");
        assert!(
            page.contains(
                "aria-invalid=\"true\" aria-describedby=\"room-temperature-error offset-state\""
            ),
            "{page}"
        );
        test.post_form("/nabd/climate", &[("action", "reset")])
            .await?;
        assert_eq!(room_settings(&db).await?, RoomSettings::default());

        let page = body_text(
            test.post_form(
                "/nabd/climate",
                &[
                    ("action", "alerts"),
                    ("alerts", "true"),
                    ("too_dry", "35"),
                    ("too_humid", "65"),
                ],
            )
            .await?,
        )
        .await?;
        assert!(page.contains("name=\"alerts\" data-bool checked"), "{page}");
        let settings = room_settings(&db).await?;
        assert!(settings.alerts);
        assert_eq!(
            settings.thresholds,
            Thresholds {
                too_dry: 35,
                too_humid: 65
            }
        );
        let page = body_text(
            test.post_form(
                "/nabd/climate",
                &[
                    ("action", "alerts"),
                    ("alerts", "true"),
                    ("too_dry", "60"),
                    ("too_humid", "65"),
                ],
            )
            .await?,
        )
        .await?;
        assert!(
            page.contains("id=\"thresholds-error\" data-card-message>Ces seuils ne conviennent pas. Trop sec : entre 10 et 60 %. Trop humide : entre 40 et 90 %. Laissez au moins 10 % d&#39;écart entre les deux."),
            "{page}"
        );
        assert_eq!(room_settings(&db).await?.thresholds.too_dry, 35);
        let response = test
            .post_form("/nabd/climate", &[("action", "other")])
            .await?;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);

        // The history: the board, corrected at the time of the page; its
        // steady temperature, the raw one for the rows before 1.14 (NULL).
        db.execute(
            "INSERT INTO nabd_climate_reading (at, board_temperature, board_humidity) \
             SELECT date_trunc('minute', now()) - make_interval(mins => n), 30.4, 35 \
             FROM generate_series(11, 40) AS n",
            &[],
        )
        .await?;
        db.execute(
            "INSERT INTO nabd_climate_reading \
             (at, board_temperature, board_humidity, board_steady_temperature) \
             SELECT date_trunc('minute', now()) - make_interval(mins => n), 31.4, 33, 29.4 \
             FROM generate_series(1, 10) AS n",
            &[],
        )
        .await?;
        let page = body_text(test.get("/nabd/climate").await?).await?;
        // Each chart drawn twice.
        assert_eq!(page.matches("<svg class=").count(), 4, "{page}");
        assert!(
            page.contains("Sur 24 heures : de 21,7 à 22,7\u{a0}°C"),
            "{page}"
        );
        Ok(())
    }

    /// Tell the temperature: the sounds of the weather to the degree, the
    /// word of the air when its voice is ready.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn say_now_postgres() -> anyhow::Result<()> {
        let (address, mut packets) = scripted_nabd("idle", gestalt_answer).await?;
        let test = TestApp::with_database(move |settings| settings.nabd = address).await?;
        let put = || -> anyhow::Result<axum::extract::Request> {
            Ok(test
                .request("PUT", "/nabd/climate")?
                .body(axum::body::Body::empty())?)
        };
        assert_eq!(body_json(test.send(put()?).await?).await?["status"], "ok");
        let mut said = None;
        while let Ok(packet) = packets.try_recv() {
            if packet["type"] == "command" {
                said = Some(packet["sequence"][0]["audio"].clone());
            }
        }
        // 30.4 − 7.7 = 22.7: 23 degrees; no voice prepared here.
        assert_eq!(
            said,
            Some(json!(["nabweatherd/temp/23.mp3", "nabweatherd/degree.mp3"]))
        );
        let voices = test.directory.path().join(nabvoices::VOICES_DIR);
        std::fs::create_dir_all(&voices)?;
        let word = Air::Pleasant.phrase(true);
        std::fs::write(nabvoices::path(&voices, word, Tone::Normal), b"ID3")?;
        test.send(put()?).await?;
        let mut said = None;
        while let Ok(packet) = packets.try_recv() {
            if packet["type"] == "command" {
                said = Some(packet["sequence"][0]["audio"][2].clone());
            }
        }
        assert_eq!(said, Some(json!(nabvoices::resource(word, Tone::Normal))));
        Ok(())
    }
}
