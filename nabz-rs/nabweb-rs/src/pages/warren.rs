//! The row of the warren (« Garenne », new in nabz; `warren` in the code,
//! `nabwarrend` for its tables, as the services of pynab): rabbits married
//! into a family move their ears together through Nostr (nabz-rs/src/warren).
//! The row draws and checks the codes of four words, keeps the name of the
//! rabbit, the people allowed to write to it and the relays, and asks nabz
//! to leave the family; nabz writes back the key of the rabbit (public
//! part only), the members and how the last pairing ended. Saved in the
//! tables of the migration 0006_warren, then nabz is told (SIGUSR1).
//!
//! Since 1.17 (migration 0022_kin), the family has roles, read from the
//! table of the members that nabz fills from the family records: the
//! couple, its kits, a simple family from before. The part Family of the
//! row shows the situation of this rabbit ([`Situation`]: its sentences,
//! the codes it can give, its leave), its family tree (names only, nested
//! lists) and, folded, « Deep in the meadow », its crushes. One field
//! accepts every code: the rabbit that gave it chose what it makes
//! (`pairing_intent`).
//!
//! The words: the French list of BIP-39 without accents
//! (data/mots-garenne.txt, MIT licence, its notice in the file).

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use askama::Template;
use axum::Extension;
use axum::extract::{Form, State};
use axum::response::Response;
use jiff::civil::Date;
use nabpresence::settings::{MAX_NAME, valid_name};
use nabpresence::warren::{
    CRUSH_PASSED_SHOWN_DAYS, DAY_SECS, FamilyRole, Intent, MAX_CRUSHES, MAX_MEMBERS, MAX_RELAYS,
    Relation, RelayUrl, SILENT_DAYS, SQL_ON_MASTODON,
};
use nabweb_settings::text::and_list;
use sha2::{Digest, Sha256};
use tokio_postgres::Client;

use crate::app::{App, AppError, html};
use crate::auth::Session;
use crate::i18n::{Lang, interpolate};

/// The words of the codes: 2048, so 11 bits each (44 for a code).
const WORDS_FILE: &str = include_str!("../../data/mots-garenne.txt");
const WORDS: usize = 4;
/// A code lives this long.
const CODE_MINUTES: i32 = 10;
pub const MAX_HUMANS: usize = 16;
/// The words of a print of a key (33 bits).
const PRINT_WORDS: usize = 3;
/// The last actions of the remote help shown (nabz keeps 20).
const HELPED_SHOWN: i64 = 5;
/// The earliest wedding date: the Nabaztag was born in 2005.
const FIRST_WEDDING: Date = jiff::civil::date(2005, 1, 1);

fn words() -> &'static [&'static str] {
    static WORDS_LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS_LIST.get_or_init(|| {
        WORDS_FILE
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .collect()
    })
}

/// A new code: four words drawn by the system's generator.
fn new_code() -> anyhow::Result<String> {
    let list = words();
    let mut bytes = [0u8; 2 * WORDS];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("random: {error}"))?;
    let drawn: Vec<&str> = bytes
        .chunks(2)
        // 2048 words: 11 bits of each pair, uniform.
        .map(|pair| list[usize::from(u16::from_le_bytes([pair[0], pair[1]])) % list.len()])
        .collect();
    Ok(drawn.join("-"))
}

/// A code typed in the row: four words of the list, whatever the case,
/// the accents and what separates them; kept as `mot-mot-mot-mot`.
fn typed_code(text: &str) -> Option<String> {
    if text.len() > 200 {
        return None;
    }
    // The words of the list have no accent.
    let text = nabweb_settings::text::fold(text);
    let typed: Vec<&str> = text
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|word| !word.is_empty())
        .collect();
    let list = words();
    (typed.len() == WORDS && typed.iter().all(|word| list.contains(word))).then(|| typed.join("-"))
}

/// The `npub1…` of a public key (hexadecimal, as nabz writes it).
fn npub(hex: &str) -> Option<String> {
    let bytes = decode_hex(hex)?;
    let hrp = bech32::Hrp::parse("npub").ok()?;
    bech32::encode::<bech32::Bech32>(hrp, &bytes).ok()
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..32)
        .map(|index| u8::from_str_radix(&hex[2 * index..2 * index + 2], 16).ok())
        .collect()
}

/// A key typed in the row (`npub1…`, or 64 hexadecimal digits), kept in
/// lower case hexadecimal.
fn typed_key(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() == 64 {
        return decode_hex(text).map(|_| text.to_ascii_lowercase());
    }
    if !text.starts_with("npub1") || text.len() > 100 {
        return None;
    }
    let (hrp, bytes) = bech32::decode(text).ok()?;
    if hrp.as_str() != "npub" || bytes.len() != 32 {
        return None;
    }
    Some(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// A relay typed in the row, as nabz reads it (nabpresence::warren):
/// `wss://`, or `ws://` for a relay of the house; kept as written there.
fn typed_relay(text: &str) -> Option<String> {
    RelayUrl::parse(text.trim()).map(|url| url.to_string())
}

/// The print of a key (hexadecimal): three words of the list drawn from
/// its SHA-256, the same on every rabbit. Two people compare the prints
/// on their rows: the same words, the right rabbit.
fn print(hex: &str) -> Option<String> {
    let digest = Sha256::digest(decode_hex(hex)?);
    let list = words();
    let bits = u64::from_be_bytes(digest.get(..8)?.try_into().ok()?);
    let drawn: Vec<&str> = (0..PRINT_WORDS)
        // 11 bits a word, from the first.
        .map(|index| list[usize::try_from(bits >> (53 - 11 * index) & 0x7ff).unwrap_or(0)])
        .collect();
    Some(drawn.join("-"))
}

/// A person allowed to write to the rabbit.
pub struct Human {
    id: i32,
    name: String,
    npub: String,
    /// « Can restart and shut down the rabbit » (/etat, /redemarrer,
    /// /eteindre): off by default.
    admin: bool,
    /// « Receives the alerts » (1.15): off by default.
    alerts: bool,
}

/// An action of the remote help (1.15), written by nabz: when, who, what.
pub struct Helped {
    when: String,
    person: String,
    what: String,
}

/// What the remote help did (`nabwarrend_help.action`), told to the person.
/// The words are those of the CHECK of the table (migrations 0018, 0025); a word
/// it did not know, by its name.
fn helped_text(lang: Lang, action: &str) -> String {
    match action {
        "upgrade" => lang.t("Upgrade started").to_owned(),
        "nabz" => lang.t("Services restarted").to_owned(),
        "nabd-rs" => lang.t("Lights, ears and sounds restarted").to_owned(),
        "nabweb" => lang.t("Web interface restarted").to_owned(),
        "nabz-bt" => lang.t("Bluetooth restarted").to_owned(),
        "journal" => lang.t("Last errors sent").to_owned(),
        service => interpolate(lang.t("%(service)s restarted"), &[("service", service)]),
    }
}

/// A member of the family (the other rabbits).
pub struct Member {
    /// Its key (hexadecimal), for « Stop waiting ».
    key: String,
    name: String,
    npub: String,
    print: String,
    /// Its role seen from this rabbit (written by nabz).
    role: FamilyRole,
    /// For how long its record was not signed again (seconds), past
    /// SILENT_DAYS; None: it gives news, or it has no record (1.16).
    silent: Option<i64>,
}

impl Member {
    /// Its role, as the column Role says it.
    fn role_msgid(&self) -> &'static str {
        match self.role {
            FamilyRole::Spouse => "spouse",
            FamilyRole::Parent => "parent",
            FamilyRole::Kit => "kit",
            FamilyRole::Member | FamilyRole::Me => "of the family",
        }
    }
}

/// A row of the lineage (`nabwarrend_kin`), names only.
pub struct Kin {
    relation: Relation,
    name: String,
    family_name: String,
    /// The spouse of a kit that left.
    partner: String,
    /// The kit whose child this grandchild is.
    via: String,
    left_burrow: bool,
}

/// What this rabbit is in its family: what the part Family says and
/// offers (the table of the part Family, docs/garenne.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Situation {
    /// No other rabbit.
    Alone,
    /// With its spouse (and their kits).
    Couple,
    /// Kits, no more spouse.
    SingleParent,
    /// At the burrow of its parents.
    Kit,
    /// A family without roles (before 1.17, or a 1.16 rabbit in it).
    Simple,
}

impl Situation {
    fn of(members: &[Member]) -> Situation {
        let has = |role| members.iter().any(|member| member.role == role);
        if members.is_empty() {
            Situation::Alone
        } else if has(FamilyRole::Parent) {
            Situation::Kit
        } else if has(FamilyRole::Spouse) {
            Situation::Couple
        } else if has(FamilyRole::Kit) {
            Situation::SingleParent
        } else {
            Situation::Simple
        }
    }
}

/// A code this rabbit can give: its button and what it makes.
pub struct GiveCode {
    intent: &'static str,
    button: String,
    note: String,
}

/// The leave of this rabbit (divorce, leave the burrow or the family).
pub struct Leave {
    button: String,
    /// « Divorce? »
    question: String,
    /// What it makes, beside the button and in the confirmation:
    /// « Pompon leaves the burrow; Caramel keeps it and the family name. »
    note: String,
}

/// A crush, deep in the meadow.
pub struct Crush {
    key: String,
    /// The crush, by its name (« a rabbit » if it has none): for a screen
    /// reader, in its button.
    who: String,
    /// « Pompon has a heart beating for Noisette. »
    text: String,
    /// « Last meeting: yesterday evening. »
    last: String,
    /// The question of « Let this crush pass ».
    question: String,
    /// « Let this crush pass » asked, not done yet.
    asked: bool,
}

/// The part Family of the row, made by [`family`] from what nabz wrote.
pub struct Family {
    /// « Family of the Carrots », or « Family ».
    heading: String,
    /// The family name alone (empty: none).
    name: String,
    /// The sentences that tell the family.
    lines: Vec<String>,
    /// The codes to give, a button each.
    codes: Vec<GiveCode>,
    /// Why no code is given (married on Mastodon, the family full).
    no_code: Option<String>,
    /// The family name can be changed here (a parent).
    rename: bool,
    /// The wedding date, to change (`yyyy-mm-dd`; empty: no couple).
    wed_date: String,
    leave: Option<Leave>,
    /// The family tree: levels, each one nested in the last line of the
    /// one before (grandparents, parents, this rabbit, kits, homes of the
    /// kits that left).
    tree: Vec<Vec<String>>,
}

/// What [`family`] reads.
struct Facts<'a> {
    lang: Lang,
    /// The name of this rabbit (empty: none).
    name: &'a str,
    members: &'a [Member],
    family_name: &'a str,
    wed: Option<Date>,
    kin: &'a [Kin],
    /// The handle of the spouse on Mastodon, and whether they are married
    /// (or else a proposal is on).
    mastodon: Option<(&'a str, bool)>,
    today: Date,
}

/// A name shown in a sentence: « a rabbit » if it has none, as nabz says
/// it (`nabpresence::warren::named`).
pub fn shown(lang: Lang, name: &str) -> &str {
    nabpresence::warren::named(name, lang == Lang::French)
}

/// « Biscotte and Flocon (of the Carrots) »: the family in brackets, if
/// it has a name.
fn with_family(names: &str, family: &str) -> String {
    if family.is_empty() {
        names.to_owned()
    } else {
        format!("{names} ({family})")
    }
}

/// The names of `rows`, each family together: « Noisette and Réglisse (of
/// the Cabbages), Pomme (of the Thyme) ».
fn by_family(lang: Lang, rows: &[&Kin]) -> String {
    let mut families: Vec<(&str, Vec<&str>)> = Vec::new();
    for row in rows {
        let name = shown(lang, &row.name);
        match families
            .iter_mut()
            .find(|(family, _)| *family == row.family_name)
        {
            Some((_, names)) => names.push(name),
            None => families.push((&row.family_name, vec![name])),
        }
    }
    families
        .iter()
        .map(|(family, names)| with_family(&and_list(names, lang.t("and")), family))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The part Family of the row (pure).
fn family(facts: &Facts) -> Family {
    let lang = facts.lang;
    let say = |msgid: &str, values: &[(&str, &str)]| interpolate(lang.t(msgid), values);
    let situation = Situation::of(facts.members);
    let own = if facts.name.is_empty() {
        lang.t("This rabbit")
    } else {
        facts.name
    };
    let with_role = |role| {
        facts
            .members
            .iter()
            .filter(move |member| member.role == role)
            .map(|member| shown(lang, &member.name))
    };
    let spouse = with_role(FamilyRole::Spouse).next().unwrap_or_default();
    let kits: Vec<&str> = with_role(FamilyRole::Kit).collect();
    let kin = |relation| -> Vec<&Kin> {
        facts
            .kin
            .iter()
            .filter(|row| row.relation == relation)
            .collect()
    };
    let parents: Vec<&str> = match kin(Relation::Parent) {
        rows if rows.is_empty() => with_role(FamilyRole::Parent).collect(),
        rows => rows.iter().map(|row| shown(lang, &row.name)).collect(),
    };
    let parents = and_list(&parents, lang.t("and"));
    let date = |day: Date| crate::dates::format(lang, day.at(0, 0, 0, 0), "j F Y");
    let mut lines = Vec::new();
    match situation {
        Situation::Alone => lines.push(lang.t("This rabbit has no family.").to_owned()),
        Situation::Couple => match facts.wed {
            Some(wed) => {
                lines.push(say(
                    "%(a)s and %(b)s, married since %(date)s.",
                    &[("a", own), ("b", spouse), ("date", &date(wed))],
                ));
                let next = nabweb_settings::calendar::next_anniversary(wed, facts.today);
                if let Some((day, wedding)) = next.and_then(|(day, years)| {
                    Some((
                        day,
                        nabpresence::warren::wedding(years, lang == Lang::French)?,
                    ))
                }) {
                    lines.push(say(
                        "On %(date)s: %(wedding)s.",
                        &[("date", &date(day)), ("wedding", &wedding)],
                    ));
                }
            }
            None => lines.push(say(
                "%(a)s and %(b)s are married.",
                &[("a", own), ("b", spouse)],
            )),
        },
        Situation::Kit => lines.push(say(
            "%(name)s, kit of %(parents)s.",
            &[("name", own), ("parents", &parents)],
        )),
        Situation::Simple => lines.push(
            lang.t("A family from before 1.17, without roles: no couple, no kits.")
                .to_owned(),
        ),
        Situation::SingleParent => {}
    }
    let free = MAX_MEMBERS.saturating_sub(facts.members.len() + 1);
    // The most kits depends on the parents in the burrow: six for a couple,
    // seven for a single parent (the family holds MAX_MEMBERS rabbits).
    let parents_here = match situation {
        Situation::Couple => 2,
        Situation::SingleParent => 1,
        _ => 0,
    };
    if !kits.is_empty() && parents_here > 0 {
        lines.push(say(
            "Kits (baby rabbits): %(names)s (%(count)s, up to %(most)s).",
            &[
                ("names", &kits.join(", ")),
                ("count", &kits.len().to_string()),
                ("most", &(MAX_MEMBERS - parents_here).to_string()),
            ],
        ));
    }
    let give = |intent: Intent, button: &str, note: String| GiveCode {
        intent: intent.as_str(),
        button: lang.t(button).to_owned(),
        note,
    };
    let marry = |note: String| give(Intent::Marry, "Propose to a rabbit", note);
    let usual = || {
        lang.t(
            "The rabbit gives a code of four words, for ten minutes, to type on the other rabbit.",
        )
        .to_owned()
    };
    let kit = || {
        give(
            Intent::Kit,
            "Welcome a kit",
            lang.t("This rabbit gives a code to type on another rabbit, with no family nor spouse: that rabbit is born into this family and takes its name.")
                .to_owned(),
        )
    };
    let mut codes = match situation {
        Situation::Alone | Situation::Simple => vec![marry(usual())],
        Situation::Kit => vec![marry(say(
            "To found its own family: %(name)s will leave the burrow of its parents.",
            &[("name", own)],
        ))],
        Situation::Couple => vec![kit()],
        Situation::SingleParent => vec![kit(), marry(usual())],
    };
    let mut no_code = None;
    if free == 0 {
        codes.clear();
        no_code = Some(say(
            "The family is full (%(count)s rabbits).",
            &[("count", &MAX_MEMBERS.to_string())],
        ));
    } else if let Some((handle, married)) = facts.mastodon {
        codes.clear();
        no_code = Some(say(
            if married {
                "Already married on Mastodon (with %(handle)s): a rabbit has one spouse only. To marry in the Warren, divorce first in the Mastodon row."
            } else {
                "A marriage is under way on Mastodon (with %(handle)s): a rabbit has one spouse only. To marry in the Warren, end it first in the Mastodon row."
            },
            &[("handle", handle)],
        ));
    }
    let leave = |button: &str, question: &str, note: String| {
        Some(Leave {
            button: lang.t(button).to_owned(),
            question: lang.t(question).to_owned(),
            note,
        })
    };
    let leave = match situation {
        Situation::Alone => None,
        Situation::Couple => leave(
            "Divorce",
            "Divorce?",
            say(
                if kits.is_empty() {
                    "%(name)s leaves the burrow; %(spouse)s keeps it and the family name."
                } else {
                    "%(name)s leaves the burrow; %(spouse)s keeps it, the kits and the family name."
                },
                &[("name", own), ("spouse", spouse)],
            ),
        ),
        Situation::Kit => leave(
            "Leave the burrow",
            "Leave the burrow?",
            say(
                "%(name)s stays the kit of its parents in the family tree.",
                &[("name", own)],
            ),
        ),
        Situation::SingleParent | Situation::Simple => leave(
            "Leave the family",
            "Leave the family?",
            lang.t("The other rabbits are told.").to_owned(),
        ),
    };
    // The tree: two generations above, two below.
    let mut tree = Vec::new();
    for (relation, msgid) in [
        (Relation::Grandparent, "Grandparents: %(names)s"),
        (Relation::Parent, "Parents: %(names)s"),
    ] {
        let rows = kin(relation);
        if !rows.is_empty() {
            tree.push(vec![say(msgid, &[("names", &by_family(lang, &rows))])]);
        }
    }
    let couple: Vec<&str> = [own, spouse]
        .into_iter()
        .filter(|name| !name.is_empty())
        .collect();
    tree.push(vec![with_family(
        &and_list(&couple, lang.t("and")),
        facts.family_name,
    )]);
    let children = kin(Relation::Child);
    if !children.is_empty() {
        let names: Vec<String> = children
            .iter()
            .map(|row| {
                let name = shown(lang, &row.name);
                if row.left_burrow {
                    format!("{name} ({})", lang.t("left the burrow"))
                } else {
                    name.to_owned()
                }
            })
            .collect();
        tree.push(vec![say(
            "Kits: %(names)s",
            &[("names", &names.join(", "))],
        )]);
    }
    let grandchildren = kin(Relation::Grandchild);
    let homes: Vec<String> = children
        .iter()
        .filter_map(|child| {
            let kits: Vec<&str> = grandchildren
                .iter()
                .filter(|row| row.via == child.name)
                .map(|row| shown(lang, &row.name))
                .collect();
            (!kits.is_empty()).then(|| {
                let home: Vec<&str> = [child.name.as_str(), child.partner.as_str()]
                    .into_iter()
                    .filter(|name| !name.is_empty())
                    .collect();
                say(
                    "Home of %(home)s: %(kits)s",
                    &[
                        (
                            "home",
                            &with_family(&and_list(&home, lang.t("and")), &child.family_name),
                        ),
                        ("kits", &kits.join(", ")),
                    ],
                )
            })
        })
        .collect();
    if !homes.is_empty() {
        tree.push(homes);
    }
    if tree.len() == 1 {
        // This rabbit alone: no tree.
        tree.clear();
    }
    Family {
        // Alone: « Family », not the name of a family it has not.
        heading: if facts.family_name.is_empty() || situation == Situation::Alone {
            lang.t("Family").to_owned()
        } else {
            say("Family %(name)s", &[("name", facts.family_name)])
        },
        name: facts.family_name.to_owned(),
        lines,
        codes,
        no_code,
        rename: matches!(situation, Situation::Couple | Situation::SingleParent),
        wed_date: match (situation, facts.wed) {
            (Situation::Couple, Some(wed)) => wed.to_string(),
            _ => String::new(),
        },
        leave,
        tree,
    }
}

pub struct Relay {
    id: i32,
    url: String,
}

#[derive(Template)]
#[template(path = "nabwarrend/settings.html")]
struct Card {
    lang: Lang,
    csrf_token: String,
    error: Option<String>,
    enabled: bool,
    name: String,
    speak_messages: bool,
    /// The alerts sent to the people who receive them (1.15).
    alert_upgrade: bool,
    alert_failure: bool,
    alert_room: bool,
    /// The remote help (1.15): off by default.
    remote_help: bool,
    /// Its last actions, the latest first.
    helped: Vec<Helped>,
    /// The key of the rabbit (empty until nabz made it), and its print.
    npub: String,
    print: String,
    /// nabz waits for the network time before it starts the warren.
    waiting_clock: bool,
    members: Vec<Member>,
    /// The part Family: what the situation of this rabbit says and offers.
    family: Family,
    /// The members that give no news, with « Stop waiting ».
    silent: Vec<Silent>,
    /// Deep in the meadow: the crushes, those passed lately, and whether
    /// one more is possible.
    crushes: Vec<Crush>,
    passed: Vec<String>,
    crushes_full: bool,
    /// Today (`yyyy-mm-dd`): the latest wedding date.
    today: String,
    /// The earliest wedding date (`yyyy-mm-dd`).
    first_wedding: String,
    humans: Vec<Human>,
    relays: Vec<Relay>,
    connected: i32,
    /// The role of this rabbit in the pairing (`pairing_role`): "propose"
    /// (it gave a code), "accept" (it typed one) or "none" (no code under
    /// way).
    pairing_role: String,
    code: String,
    minutes_left: i32,
    /// A code typed more than a minute ago, still without an answer.
    slow: bool,
    /// How the last pairing ended, translated (empty: nothing to say).
    pairing_news: String,
    leave_pending: bool,
    /// What the card answers: the part of the row marked as the message of
    /// the action just done (`data-card-message`, nabz.js).
    answer: Answer,
    max_name: usize,
    humans_full: bool,
    relays_full: bool,
}

/// A member that gives no news.
pub struct Silent {
    key: String,
    /// The member, by its name: for a screen reader, in its button.
    who: String,
    /// « Caramel has given no news for 3 months. »
    text: String,
    /// The question of « Stop waiting ».
    question: String,
    /// « Stop waiting » asked, not done yet.
    asked: bool,
}

/// What a card answers. A lasting state (a code shown, a leave asked) is
/// the message of the card only when it is the answer of the action just
/// done: marked after every action, it would take the focus and the
/// "Saved." of all the others (nabz.js, `data-card-message`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The card loaded (Refresh): the state of the pairing is the answer.
    Shown,
    /// A code given or typed: the code shown is the answer.
    Pairing,
    /// A request to nabz (leave, stop waiting, let a crush pass): its note
    /// is the answer.
    Asked,
    /// Any other action: only a refusal speaks.
    Other,
}

impl Answer {
    /// Is the state of the pairing (its code, how it ended) the answer?
    fn pairing(self) -> bool {
        matches!(self, Answer::Shown | Answer::Pairing)
    }

    fn asked(self) -> bool {
        self == Answer::Asked
    }

    /// The answer of an `action` accepted.
    fn of_action(action: &str) -> Answer {
        match action {
            "propose" | "accept" => Answer::Pairing,
            "leave" | "forget" | "let_pass" => Answer::Asked,
            _ => Answer::Other,
        }
    }
}

fn news(lang: Lang, state: &str) -> String {
    let msgid = match state {
        "done" => "Married! Compare the prints on both rabbits: the same words, the right rabbit.",
        "expired" => {
            "The code expired without an answer. A rabbit older than 1.17 cannot answer a rabbit already in a family: update it first."
        }
        "full" => {
            let count = MAX_MEMBERS.to_string();
            return interpolate(
                lang.t("The family is full (%(count)s rabbits)."),
                &[("count", count.as_str())],
            );
        }
        "busy" => "This rabbit is already in a family: leave it before accepting a code.",
        "failed" => "This code could not be used: give or type another one.",
        "born" => "A kit is born into the family!",
        "crush" => "A crush, deep in the meadow.",
        "adoption" => "This rabbit already has its parents: it cannot be born into another family.",
        "married" => "This rabbit is already married.",
        "kin" => "It is already a rabbit of the family.",
        "crushes" => "One of the two rabbits has three crushes already.",
        "old" => "The other rabbit must be in version 1.17 or later for a crush.",
        _ => return String::new(),
    };
    lang.t(msgid).to_owned()
}

/// The members of the family, this rabbit apart, with their roles and how
/// long their records were not signed again.
async fn members(db: &Client, own: &str) -> Result<Vec<Member>, AppError> {
    let silent_after = i64::try_from(SILENT_DAYS * DAY_SECS).unwrap_or(i64::MAX);
    Ok(db
        .query(
            // signed_at: milliseconds.
            "SELECT m.name, m.public_key::text, m.role, \
             (extract(epoch FROM now())::bigint * 1000 - r.signed_at) / 1000 \
             FROM nabwarrend_member m LEFT JOIN nabwarrend_record r USING (public_key) \
             WHERE m.present AND m.public_key <> $1 ORDER BY m.name, m.public_key",
            &[&own],
        )
        .await?
        .iter()
        .map(|row| {
            let key: String = row.try_get(1)?;
            let role: String = row.try_get(2)?;
            let quiet: Option<i64> = row.try_get(3)?;
            Ok(Member {
                name: row.try_get(0)?,
                npub: npub(&key).unwrap_or_default(),
                print: print(&key).unwrap_or_default(),
                role: FamilyRole::from_name(&role).unwrap_or_default(),
                silent: quiet.filter(|quiet| *quiet > silent_after),
                key,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?)
}

/// The lineage of this rabbit, oldest first.
async fn lineage(db: &Client) -> Result<Vec<Kin>, AppError> {
    Ok(db
        .query(
            "SELECT relation, name, family_name, partner, via, left_burrow \
             FROM nabwarrend_kin ORDER BY at, id",
            &[],
        )
        .await?
        .iter()
        .map(|row| {
            // A word of the CHECK this version does not know: skipped.
            let Some(relation) = Relation::from_name(row.try_get(0)?) else {
                return Ok(None);
            };
            Ok(Some(Kin {
                relation,
                name: row.try_get(1)?,
                family_name: row.try_get(2)?,
                partner: row.try_get(3)?,
                via: row.try_get(4)?,
                left_burrow: row.try_get(5)?,
            }))
        })
        .filter_map(Result::transpose)
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?)
}

/// The crushes of this rabbit (`name`), and those passed in the last days.
async fn crushes(
    db: &Client,
    lang: Lang,
    name: &str,
    asked: &str,
    zone: &jiff::tz::TimeZone,
    today: Date,
) -> Result<(Vec<Crush>, Vec<String>), AppError> {
    let own = if name.is_empty() {
        lang.t("This rabbit")
    } else {
        name
    };
    let mut crushes = Vec::new();
    let mut passed = Vec::new();
    // The dates of nabwarrend_crush: milliseconds.
    let shown_since = jiff::Timestamp::now().as_millisecond()
        - i64::try_from(CRUSH_PASSED_SHOWN_DAYS * DAY_SECS * 1000).unwrap_or(i64::MAX);
    for row in db
        .query(
            "SELECT public_key::text, name, family_name, last_meadow, passed_at IS NOT NULL \
             FROM nabwarrend_crush WHERE passed_at IS NULL OR passed_at > $1 ORDER BY since",
            &[&shown_since],
        )
        .await?
    {
        let key: String = row.try_get(0)?;
        let crush: &str = row.try_get(1)?;
        if row.try_get(4)? {
            passed.push(interpolate(
                lang.t("A crush has passed (%(name)s)."),
                &[("name", shown(lang, crush))],
            ));
            continue;
        }
        let family: &str = row.try_get(2)?;
        let whole = if family.is_empty() {
            shown(lang, crush).to_owned()
        } else {
            format!("{} {family}", shown(lang, crush))
        };
        let last: Option<i64> = row.try_get(3)?;
        let last = last.and_then(|at| jiff::Timestamp::from_millisecond(at).ok());
        let last = match last.map(|at| at.to_zoned(zone.clone()).date()) {
            None => lang.t("No meeting yet.").to_owned(),
            Some(day) => {
                let when = match day.until(today).map_or(2, |span| span.get_days()) {
                    0 => lang.t("this evening").to_owned(),
                    1 => lang.t("yesterday evening").to_owned(),
                    _ => crate::dates::format(lang, day.at(0, 0, 0, 0), "j F"),
                };
                interpolate(lang.t("Last meeting: %(when)s."), &[("when", &when)])
            }
        };
        crushes.push(Crush {
            text: interpolate(
                lang.t("%(name)s has a heart beating for %(crush)s."),
                &[("name", own), ("crush", &whole)],
            ),
            last,
            question: interpolate(
                lang.t("Let this crush pass? The tie with %(name)s fades away."),
                &[("name", shown(lang, crush))],
            ),
            who: shown(lang, crush).to_owned(),
            asked: asked == key,
            key,
        });
    }
    Ok((crushes, passed))
}

async fn render(
    app: &App,
    session: &Session,
    error: Option<String>,
    answer: Answer,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let row = db
        .query_one(
            "SELECT enabled, name, speak_messages, public_key, pairing_role, pairing_code, \
             GREATEST(0, ceil(extract(epoch FROM pairing_expires - now()) / 60))::integer, \
             pairing_state, leave_requested, relays_connected, waiting_clock, \
             alert_upgrade, alert_failure, alert_room, remote_help, \
             COALESCE(pairing_expires < now() + make_interval(mins => $1 - 1), false), \
             COALESCE(NULLIF(family_name_request, ''), family_name), \
             COALESCE(wed_at_request, wed_at), forget_request, let_pass_request \
             FROM nabwarrend_config WHERE id = 1",
            &[&CODE_MINUTES],
        )
        .await?;
    let card = app.card(session).await?;
    let lang = card.lang;
    let own: String = row.try_get(3)?;
    let name: String = row.try_get(1)?;
    let members = members(&db, &own).await?;
    let humans = db
        .query(
            "SELECT id, name, public_key, admin, alerts FROM nabwarrend_human ORDER BY name",
            &[],
        )
        .await?
        .iter()
        .map(|row| {
            Ok(Human {
                id: row.try_get(0)?,
                name: row.try_get(1)?,
                npub: npub(row.try_get(2)?).unwrap_or_default(),
                admin: row.try_get(3)?,
                alerts: row.try_get(4)?,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let relays = db
        .query("SELECT id, url FROM nabwarrend_relay ORDER BY id", &[])
        .await?
        .iter()
        .map(|row| {
            Ok(Relay {
                id: row.try_get(0)?,
                url: row.try_get(1)?,
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
    let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
    let helped = db
        .query(
            "SELECT done_at, person, action FROM nabwarrend_help ORDER BY id DESC LIMIT $1",
            &[&HELPED_SHOWN],
        )
        .await?
        .iter()
        .map(|row| {
            let at: jiff::Timestamp = row.try_get(0)?;
            Ok(Helped {
                when: crate::dates::format(lang, at.to_zoned(zone.clone()).datetime(), "j F, H:i"),
                person: row.try_get(1)?,
                what: helped_text(lang, row.try_get(2)?),
            })
        })
        .collect::<Result<Vec<_>, tokio_postgres::Error>>()?;
    // Married on Mastodon, or being married: no wedding here.
    let mastodon: Option<(String, bool)> = db
        .query_opt(
            &format!(
                "SELECT COALESCE(spouse_handle, ''), spouse_pairing_state = 'married' \
                 FROM nabmastodond_config WHERE id = 1 AND {SQL_ON_MASTODON}"
            ),
            &[],
        )
        .await?
        .map(|row| Ok::<_, tokio_postgres::Error>((row.try_get(0)?, row.try_get(1)?)))
        .transpose()?;
    // The name and the date asked, until nabz has written them.
    let wed_at: Option<i64> = row.try_get(17)?;
    let kin = lineage(&db).await?;
    let family_name: String = row.try_get(16)?;
    let family = family(&Facts {
        lang,
        name: &name,
        members: &members,
        family_name: &family_name,
        wed: wed_at.and_then(|at| crate::pages::birthdays::wedding_day(at, &zone)),
        kin: &kin,
        mastodon: mastodon
            .as_ref()
            .map(|(handle, married)| (handle.as_str(), *married)),
        today,
    });
    let forget: String = row.try_get(18)?;
    let silent = members
        .iter()
        .filter_map(|member| {
            // Whole months only: « 3 months », not « 3 months, 1 week ».
            const MONTH: i64 = 30 * 86_400;
            let quiet = member.silent? / MONTH * MONTH;
            let who = shown(lang, &member.name);
            Some(Silent {
                key: member.key.clone(),
                who: who.to_owned(),
                text: interpolate(
                    lang.t("%(name)s has given no news for %(time)s."),
                    &[("name", who), ("time", &crate::dates::timesince(lang, quiet))],
                ),
                question: interpolate(
                    lang.t("Stop waiting for %(name)s? This rabbit takes it out of its family; if it comes back, it will be in the family again."),
                    &[("name", who)],
                ),
                asked: forget == member.key,
            })
        })
        .collect();
    let let_pass: String = row.try_get(19)?;
    let (crushes, passed) = crushes(&db, lang, &name, &let_pass, &zone, today).await?;
    let minutes_left: Option<i32> = row.try_get(6)?;
    let mut pairing_role: String = row.try_get(4)?;
    if minutes_left.unwrap_or(0) == 0 {
        // Past its end: nabz is about to erase it.
        pairing_role = "none".to_owned();
    }
    let state: String = row.try_get(7)?;
    html(
        &Card {
            pairing_news: if pairing_role == "none" {
                news(lang, &state)
            } else {
                String::new()
            },
            lang,
            csrf_token: card.csrf_token,
            error,
            enabled: row.try_get(0)?,
            name,
            speak_messages: row.try_get(2)?,
            alert_upgrade: row.try_get(11)?,
            alert_failure: row.try_get(12)?,
            alert_room: row.try_get(13)?,
            remote_help: row.try_get(14)?,
            helped,
            npub: npub(&own).unwrap_or_default(),
            print: print(&own).unwrap_or_default(),
            waiting_clock: row.try_get(10)?,
            humans_full: humans.len() >= MAX_HUMANS,
            relays_full: relays.len() >= MAX_RELAYS,
            members,
            family,
            silent,
            crushes_full: crushes.len() >= MAX_CRUSHES,
            crushes,
            passed,
            today: today.to_string(),
            first_wedding: FIRST_WEDDING.to_string(),
            humans,
            relays,
            connected: row.try_get(9)?,
            pairing_role,
            code: row.try_get(5)?,
            minutes_left: minutes_left.unwrap_or(0),
            slow: row.try_get(15)?,
            leave_pending: row.try_get(8)?,
            answer,
            max_name: MAX_NAME,
        },
        &card.locale,
    )
}

pub async fn settings(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
) -> Result<Response, AppError> {
    render(&app, &session, None, Answer::Shown).await
}

/// Why the row refused an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Name,
    Key,
    Code,
    Disabled,
    Relay,
    Crushes,
    WedDate,
    FullHumans,
    FullRelays,
    Taken,
    InvalidValue,
    UnknownAction,
}

impl Refusal {
    fn message(self, lang: Lang) -> String {
        let counted = |msgid: &str, count: usize| {
            interpolate(lang.t(msgid), &[("count", count.to_string().as_str())])
        };
        match self {
            Refusal::Name => counted(
                "A name has 1 to %(count)s characters, on one line, without invisible characters.",
                MAX_NAME,
            ),
            Refusal::Key => lang
                .t("A Nostr public key starts with npub1 (or is 64 hexadecimal digits).")
                .to_owned(),
            Refusal::Code => lang
                .t("A code is four words of the list, such as carotte-lune-violon-tambour: check the spelling.")
                .to_owned(),
            Refusal::Disabled => lang.t("Turn the warren on first.").to_owned(),
            Refusal::Crushes => lang
                .t("Three crushes already: let one pass first.")
                .to_owned(),
            Refusal::WedDate => lang
                .t("The wedding date is between 1 January 2005 (the first Nabaztag) and today.")
                .to_owned(),
            Refusal::Relay => lang
                .t("A relay address starts with wss:// (ws://, unencrypted, only for a relay of the house: a name without a dot, .local, .lan or a private address).")
                .to_owned(),
            Refusal::FullHumans => counted("%(count)s people at most.", MAX_HUMANS),
            Refusal::FullRelays => counted("%(count)s relays at most.", MAX_RELAYS),
            Refusal::Taken => lang.t("Already in the list.").to_owned(),
            Refusal::InvalidValue => lang.t("Invalid value").to_owned(),
            Refusal::UnknownAction => lang.t("Unknown action").to_owned(),
        }
    }
}

/// Adds a row to `table` (humans or relays), at most `max`: the count and
/// the insertion in one transaction, the table locked meanwhile.
async fn add_row(
    app: &App,
    table: &str,
    insert: &str,
    values: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    max: usize,
    full: Refusal,
) -> Result<Result<(), Refusal>, AppError> {
    let mut db = app.db.dedicated().await?;
    let transaction = db.transaction().await?;
    transaction
        .batch_execute(&format!("LOCK TABLE {table} IN SHARE ROW EXCLUSIVE MODE"))
        .await?;
    let count: i64 = transaction
        .query_one(&format!("SELECT count(*) FROM {table}"), &[])
        .await?
        .try_get(0)?;
    if usize::try_from(count).is_ok_and(|count| count >= max) {
        return Ok(Err(full));
    }
    let added = transaction.execute(insert, values).await?;
    transaction.commit().await?;
    Ok(if added == 0 {
        Err(Refusal::Taken)
    } else {
        Ok(())
    })
}

async fn enabled(db: &Client) -> Result<bool, AppError> {
    Ok(db
        .query_one("SELECT enabled FROM nabwarrend_config WHERE id = 1", &[])
        .await?
        .try_get(0)?)
}

/// Starts a pairing: `role` and `code`, for ten minutes; what a code
/// given makes (`intent`; ignored by nabz for a code typed).
async fn pair(db: &Client, role: &str, code: &str, intent: Intent) -> Result<(), AppError> {
    db.execute(
        "UPDATE nabwarrend_config SET pairing_role = $1, pairing_code = $2, \
         pairing_expires = now() + make_interval(mins => $3), pairing_state = 'waiting', \
         pairing_intent = $4 WHERE id = 1",
        &[&role, &code, &CODE_MINUTES, &intent.as_str()],
    )
    .await?;
    Ok(())
}

/// A date typed in the row (`yyyy-mm-dd`, as a date field sends it), from
/// FIRST_WEDDING to `today`.
fn typed_wed_date(text: &str, today: Date) -> Option<Date> {
    let date: Date = text.trim().parse().ok()?;
    (text.trim().len() == 10 && (FIRST_WEDDING..=today).contains(&date)).then_some(date)
}

async fn apply_action(
    app: &App,
    db: &Client,
    form: &HashMap<String, String>,
) -> Result<Result<(), Refusal>, AppError> {
    let field = |name: &str| form.get(name).map_or("", |value| value.trim()).to_owned();
    let id = || {
        field("id")
            .parse::<i32>()
            .map_err(|_| Refusal::InvalidValue)
    };
    match field("action").as_str() {
        "settings" => {
            let name = field("name");
            if !name.is_empty() && !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let ticked = |name: &str| field(name) == "on";
            db.execute(
                "UPDATE nabwarrend_config SET enabled = $1, name = $2, speak_messages = $3, \
                 alert_upgrade = $4, alert_failure = $5, alert_room = $6, remote_help = $7 \
                 WHERE id = 1",
                &[
                    &ticked("enabled"),
                    &name,
                    &ticked("speak_messages"),
                    &ticked("alert_upgrade"),
                    &ticked("alert_failure"),
                    &ticked("alert_room"),
                    &ticked("remote_help"),
                ],
            )
            .await?;
        }
        "propose" => {
            if !enabled(db).await? {
                return Ok(Err(Refusal::Disabled));
            }
            let Some(intent) = Intent::from_name(&field("intent")) else {
                return Ok(Err(Refusal::InvalidValue));
            };
            if intent == Intent::Crush {
                let count: i64 = db
                    .query_one(
                        "SELECT count(*) FROM nabwarrend_crush WHERE passed_at IS NULL",
                        &[],
                    )
                    .await?
                    .try_get(0)?;
                if usize::try_from(count).is_ok_and(|count| count >= MAX_CRUSHES) {
                    return Ok(Err(Refusal::Crushes));
                }
            }
            pair(db, "propose", &new_code()?, intent).await?;
        }
        "accept" => {
            if !enabled(db).await? {
                return Ok(Err(Refusal::Disabled));
            }
            // Any code, whatever this rabbit's family: the rabbit that gave
            // it chose what it makes, and answers why not.
            let Some(code) = typed_code(&field("code")) else {
                return Ok(Err(Refusal::Code));
            };
            pair(db, "accept", &code, Intent::default()).await?;
        }
        // The name and the date asked to nabz, which writes them in the
        // family records (`family_name_request`, `wed_at_request`): asked
        // only if they change, a request on its way taken back otherwise.
        "family" => {
            let name = field("family_name");
            if !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            // The date, sent only for a couple: asked only if its day
            // changed (the time of the wedding kept otherwise).
            let mut wed_at_request = None;
            let dated = form.contains_key("wed_date");
            if let Some(text) = form.get("wed_date") {
                let zone = crate::dates::rabbit_zone(&app.settings.timezone_file);
                let today = jiff::Timestamp::now().to_zoned(zone.clone()).date();
                let Some(day) = typed_wed_date(text, today) else {
                    return Ok(Err(Refusal::WedDate));
                };
                let wed_at: Option<i64> = db
                    .query_one("SELECT wed_at FROM nabwarrend_config WHERE id = 1", &[])
                    .await?
                    .try_get(0)?;
                let known = wed_at.and_then(|at| crate::pages::birthdays::wedding_day(at, &zone));
                if wed_at.is_some() && known != Some(day) {
                    let at = day
                        .to_zoned(zone)
                        .map_err(|error| anyhow::anyhow!("wedding date: {error}"))?
                        .timestamp()
                        .as_millisecond();
                    wed_at_request = Some(at);
                }
            }
            db.execute(
                "UPDATE nabwarrend_config SET \
                 family_name_request = CASE WHEN family_name = $1 THEN '' ELSE $1 END, \
                 wed_at_request = CASE WHEN $3 THEN $2 ELSE wed_at_request END WHERE id = 1",
                &[&name, &wed_at_request, &dated],
            )
            .await?;
        }
        // « Stop waiting » for a member present, « Let this crush pass »
        // for a crush not passed: the key asked, for nabz.
        action @ ("forget" | "let_pass") => {
            let key = field("id");
            let asked = if action == "forget" {
                "UPDATE nabwarrend_config c SET forget_request = $1 WHERE id = 1 AND EXISTS \
                 (SELECT 1 FROM nabwarrend_member m WHERE m.public_key = $1 AND m.present \
                 AND m.public_key <> c.public_key)"
            } else {
                "UPDATE nabwarrend_config SET let_pass_request = $1 WHERE id = 1 AND EXISTS \
                 (SELECT 1 FROM nabwarrend_crush WHERE public_key = $1 AND passed_at IS NULL)"
            };
            if decode_hex(&key).is_none() || db.execute(asked, &[&key]).await? == 0 {
                return Ok(Err(Refusal::InvalidValue));
            }
        }
        "cancel" => {
            db.execute(
                "UPDATE nabwarrend_config SET pairing_role = 'none', pairing_code = '', \
                 pairing_expires = NULL, pairing_state = 'none' WHERE id = 1",
                &[],
            )
            .await?;
        }
        "leave" => {
            db.execute(
                "UPDATE nabwarrend_config SET leave_requested = true WHERE id = 1",
                &[],
            )
            .await?;
        }
        "add_human" => {
            let name = field("name");
            if !valid_name(&name) {
                return Ok(Err(Refusal::Name));
            }
            let Some(key) = typed_key(&field("key")) else {
                return Ok(Err(Refusal::Key));
            };
            return add_row(
                app,
                "nabwarrend_human",
                "INSERT INTO nabwarrend_human (name, public_key) VALUES ($1, $2) \
                 ON CONFLICT DO NOTHING",
                &[&name, &key],
                MAX_HUMANS,
                Refusal::FullHumans,
            )
            .await;
        }
        "remove_human" => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            // Her messages not said yet go with her, in the same statement.
            db.execute(
                "WITH gone AS (DELETE FROM nabwarrend_human WHERE id = $1 RETURNING public_key) \
                 DELETE FROM nabmessagesd_scheduled WHERE NOT said \
                 AND asked_by IN (SELECT $2::text || public_key FROM gone)",
                &[&id, &nabvoices::ASKED_BY_NOSTR],
            )
            .await?;
        }
        // The two boxes of a person, a closed list of columns.
        action @ ("set_admin" | "set_alerts") => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            let column = if action == "set_admin" {
                "admin"
            } else {
                "alerts"
            };
            db.execute(
                &format!("UPDATE nabwarrend_human SET {column} = $1 WHERE id = $2"),
                &[&(field(column) == "on"), &id],
            )
            .await?;
        }
        "add_relay" => {
            let Some(url) = typed_relay(&field("url")) else {
                return Ok(Err(Refusal::Relay));
            };
            return add_row(
                app,
                "nabwarrend_relay",
                "INSERT INTO nabwarrend_relay (url) VALUES ($1) ON CONFLICT DO NOTHING",
                &[&url],
                MAX_RELAYS,
                Refusal::FullRelays,
            )
            .await;
        }
        "remove_relay" => {
            let Ok(id) = id() else {
                return Ok(Err(Refusal::InvalidValue));
            };
            db.execute("DELETE FROM nabwarrend_relay WHERE id = $1", &[&id])
                .await?;
        }
        _ => return Ok(Err(Refusal::UnknownAction)),
    }
    Ok(Ok(()))
}

pub async fn save(
    State(app): State<Arc<App>>,
    Extension(session): Extension<Session>,
    Form(form): Form<HashMap<String, String>>,
) -> Result<Response, AppError> {
    let db = app.db.client().await?;
    let lang = Lang::of_locale(&app.locale().await?);
    let (error, answer) = match apply_action(&app, &db, &form).await? {
        Ok(()) => {
            app.privileged.reload("nabwarrend").await;
            let action = form.get("action").map_or("", |action| action.trim());
            (None, Answer::of_action(action))
        }
        Err(refusal) => (Some(refusal.message(lang)), Answer::Other),
    };
    render(&app, &session, error, answer).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_list() {
        let list = words();
        assert_eq!(list.len(), 2048);
        assert!(list.iter().all(|word| {
            (1..=8).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase())
        }));
        let mut sorted = list.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 2048);
    }

    #[test]
    fn codes_drawn_and_typed() -> anyhow::Result<()> {
        let code = new_code()?;
        assert_eq!(code.split('-').count(), WORDS);
        assert_eq!(typed_code(&code), Some(code.clone()));
        assert_ne!(new_code()?, code);
        for (typed, kept) in [
            (
                "abaisser-abandon-abdiquer-abeille",
                "abaisser-abandon-abdiquer-abeille",
            ),
            (
                " Abaisser abandon, ABDIQUER  abeille ",
                "abaisser-abandon-abdiquer-abeille",
            ),
            (
                "élève-abandon-abdiquer-abeille",
                "eleve-abandon-abdiquer-abeille",
            ),
        ] {
            assert_eq!(typed_code(typed).as_deref(), Some(kept), "{typed}");
        }
        for refused in [
            "",
            "abaisser-abandon-abdiquer",
            "abaisser-abandon-abdiquer-abeille-abeille",
            "abaisser-abandon-abdiquer-lapinou",
            "abaisser-abandon-abdiquer-abeilles",
        ] {
            assert_eq!(typed_code(refused), None, "{refused}");
        }
        Ok(())
    }

    #[test]
    fn keys_typed_and_shown() {
        // NIP-19's example key.
        let hex = "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d";
        let npub = "npub180cvv07tjdrrgpa0j7j7tmnyl2yr6yr7l8j4s3evf6u64th6gkwsyjh6w6";
        assert_eq!(super::npub(hex).as_deref(), Some(npub));
        assert_eq!(typed_key(npub).as_deref(), Some(hex));
        assert_eq!(
            typed_key(&format!(" {} ", hex.to_uppercase())).as_deref(),
            Some(hex)
        );
        let changed = npub.replace('w', "q");
        let nsec = npub.replace("npub", "nsec");
        let odd = format!("{}g", &hex[1..]);
        for refused in [
            "",
            "npub1",
            &npub[..npub.len() - 1],
            changed.as_str(),
            nsec.as_str(),
            &hex[1..],
            odd.as_str(),
        ] {
            assert_eq!(typed_key(refused), None, "{refused}");
        }
    }

    #[test]
    fn relays_typed() {
        assert_eq!(
            typed_relay(" wss://Nos.lol ").as_deref(),
            Some("wss://nos.lol")
        );
        assert_eq!(
            typed_relay("ws://relais.local:7777/nostr").as_deref(),
            Some("ws://relais.local:7777/nostr")
        );
        for refused in [
            "",
            "https://nos.lol",
            "wss://",
            "wss://user@nos.lol",
            "wss://nos.lol:0",
            "wss://nos.lol/?a=1",
            "wss://nos..lol",
            "wss://nos.lol/a b",
            "ws://nos.lol",
        ] {
            assert_eq!(typed_relay(refused), None, "{refused}");
        }
    }

    #[test]
    fn prints_of_the_keys() {
        // NIP-19's example key: the same print every time, three words.
        let hex = "3bf0c63fcb93463407af97a5e5ee64fa883d107ef9e558472c4eb9aaaefa459d";
        let one = print(hex).unwrap_or_default();
        assert_eq!(one.split('-').count(), PRINT_WORDS);
        assert!(one.split('-').all(|word| words().contains(&word)));
        assert_eq!(print(hex), Some(one.clone()));
        let other = hex.replace('3', "4");
        assert_ne!(print(&other), Some(one));
        assert_eq!(print("pas une clé"), None);
    }

    #[test]
    fn remote_help_told() {
        let english = Lang::of_locale("en_US");
        let french = Lang::of_locale("fr_FR");
        assert_eq!(helped_text(english, "upgrade"), "Upgrade started");
        assert_eq!(helped_text(french, "upgrade"), "Mise à jour lancée");
        assert_eq!(
            helped_text(french, "nabd-rs"),
            "Lumières, oreilles et sons relancés"
        );
        // Each word of the table said simply, translated: never the unit.
        let migration = include_str!("../../migrations/0018_nostr_help.sql");
        let words = migration
            .split_once("'^(")
            .and_then(|(_, rest)| rest.split_once(")$'"))
            .map_or("", |(words, _)| words);
        assert_eq!(words.split('|').count(), 5, "{words}");
        for word in words.split('|') {
            let told = helped_text(english, word);
            assert!(!told.contains(word), "{word}: {told}");
            assert_ne!(helped_text(french, word), told, "{word}");
        }
    }

    #[test]
    fn refusals_and_news_translated() {
        let english = Lang::of_locale("en_US");
        assert_eq!(Refusal::FullRelays.message(english), "8 relays at most.");
        assert_eq!(news(english, "none"), "");
        assert_eq!(news(english, "waiting"), "");
        assert_eq!(news(english, "full"), "The family is full (8 rabbits).");
        assert!(crate::i18n::has_french(
            "The family is full (%(count)s rabbits)."
        ));
        // Every end of the CHECK of pairing_state (migration 0022) told,
        // translated.
        let migration = include_str!("../../migrations/0022_kin.sql");
        let words = migration
            .split_once("pairing_state ~ '^(")
            .and_then(|(_, rest)| rest.split_once(")$'"))
            .map_or("", |(words, _)| words);
        assert_eq!(words.split('|').count(), 14, "{words}");
        for state in words
            .split('|')
            .filter(|state| !["none", "waiting"].contains(state))
        {
            let told = news(english, state);
            assert!(!told.is_empty(), "{state}");
            if state != "full" {
                assert!(crate::i18n::has_french(&told), "{state}");
            }
        }
        for refusal in [Refusal::Crushes, Refusal::WedDate] {
            assert!(
                crate::i18n::has_french(&refusal.message(english)),
                "{refusal:?}"
            );
        }
    }

    const KEY_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    /// A member of the family, of `role`.
    fn member(name: &str, role: FamilyRole) -> Member {
        Member {
            key: KEY_A.to_owned(),
            name: name.to_owned(),
            npub: "npub1example".to_owned(),
            print: "carotte lune".to_owned(),
            role,
            silent: None,
        }
    }

    fn kin(relation: Relation, name: &str, family_name: &str) -> Kin {
        Kin {
            relation,
            name: name.to_owned(),
            family_name: family_name.to_owned(),
            partner: String::new(),
            via: String::new(),
            left_burrow: false,
        }
    }

    /// The part Family of Pompon, in French, among `members`, with
    /// `lineage`, married on 2027-05-03 if `wed`.
    fn pompon(members: &[Member], lineage: &[Kin], wed: bool) -> Family {
        family(&Facts {
            lang: Lang::French,
            name: "Pompon",
            members,
            family_name: "des Carottes",
            wed: wed.then(|| jiff::civil::date(2027, 5, 3)),
            kin: lineage,
            mastodon: None,
            today: jiff::civil::date(2027, 12, 29),
        })
    }

    fn intents(family: &Family) -> Vec<&'static str> {
        family.codes.iter().map(|code| code.intent).collect()
    }

    /// The five situations: what each one says, the codes it gives (the
    /// table of the part Family, docs/garenne.md), its leave, its rename.
    #[test]
    fn five_situations() {
        use FamilyRole::{Kit, Member as Other, Parent, Spouse};
        let alone = pompon(&[], &[], false);
        // Alone: no name of a family it has not.
        assert_eq!(alone.heading, "Famille");
        assert_eq!(alone.lines, ["Ce lapin n'a pas de famille."]);
        assert_eq!(intents(&alone), ["marry"]);
        assert!(alone.leave.is_none() && !alone.rename && alone.tree.is_empty());

        let couple = [
            member("Caramel", Spouse),
            member("Praline", Kit),
            member("Myrtille", Kit),
        ];
        let couple = pompon(&couple, &[], true);
        assert_eq!(
            couple.lines,
            [
                "Pompon et Caramel, mariés depuis le 3 mai 2027.",
                "Le 3 mai 2028 : noces de trèfle.",
                "Lapereaux : Praline, Myrtille (2, jusqu'à 6).",
            ]
        );
        assert_eq!(couple.heading, "Famille des Carottes");
        assert_eq!(intents(&couple), ["kit"]);
        assert_eq!(couple.wed_date, "2027-05-03");
        assert!(couple.rename);
        let divorce = couple.leave.as_ref().map(|leave| {
            (
                leave.button.as_str(),
                leave.question.as_str(),
                leave.note.as_str(),
            )
        });
        assert_eq!(
            divorce,
            Some((
                "Divorcer",
                "Divorcer ?",
                "Pompon quitte le terrier ; Caramel le garde, avec les lapereaux et le nom de la famille."
            ))
        );

        let single = pompon(&[member("Praline", Kit)], &[], false);
        assert_eq!(single.lines, ["Lapereaux : Praline (1, jusqu'à 7)."]);
        assert_eq!(intents(&single), ["kit", "marry"]);
        assert!(
            single.codes[0]
                .note
                .contains("à recopier sur un autre lapin, sans famille ni conjoint"),
            "{}",
            single.codes[0].note
        );
        assert!(single.rename && single.wed_date.is_empty());

        let at_home = [
            member("Biscotte", Parent),
            member("Flocon", Parent),
            member("Praline", Other),
        ];
        let kit = pompon(&at_home, &[], false);
        assert_eq!(kit.lines, ["Pompon, lapereau de Biscotte et Flocon."]);
        assert_eq!(intents(&kit), ["marry"]);
        assert!(
            kit.codes[0]
                .note
                .contains("quittera le terrier de ses parents"),
            "{}",
            kit.codes[0].note
        );
        assert_eq!(
            kit.leave.as_ref().map(|leave| leave.button.as_str()),
            Some("Quitter le terrier")
        );
        assert!(!kit.rename);

        let simple = pompon(&[member("Tom", Other), member("", Other)], &[], false);
        assert_eq!(
            simple.lines,
            ["Une famille d'avant la 1.17, sans rôles : ni couple ni lapereaux."]
        );
        assert_eq!(intents(&simple), ["marry"]);
        assert_eq!(
            simple.leave.as_ref().map(|leave| leave.button.as_str()),
            Some("Quitter la famille")
        );
        assert!(!simple.rename);
    }

    /// A family of eight gives no code (but a crush code, apart); a rabbit
    /// married on Mastodon (or being married) neither marries nor welcomes
    /// a kit here, and is told where to divorce; a couple without kits
    /// divorces alone, a couple without a date is said married.
    #[test]
    fn no_code_when_full_or_married_elsewhere() {
        let mut eight: Vec<Member> = (0..7).map(|_| member("Praline", FamilyRole::Kit)).collect();
        eight[0].role = FamilyRole::Spouse;
        let full = pompon(&eight, &[], true);
        assert!(full.codes.is_empty());
        assert_eq!(
            full.no_code.as_deref(),
            Some("La famille est complète (8 lapins).")
        );
        let mastodon = family(&Facts {
            lang: Lang::English,
            name: "",
            members: &[],
            family_name: "",
            wed: None,
            kin: &[],
            mastodon: Some(("ami@mastodon.example", true)),
            today: jiff::civil::date(2027, 12, 29),
        });
        assert!(mastodon.codes.is_empty());
        assert_eq!(mastodon.heading, "Family");
        assert_eq!(
            mastodon.no_code.as_deref(),
            Some(
                "Already married on Mastodon (with ami@mastodon.example): a rabbit has one spouse only. To marry in the Warren, divorce first in the Mastodon row."
            )
        );
        let proposed = family(&Facts {
            lang: Lang::French,
            name: "",
            members: &[],
            family_name: "",
            wed: None,
            kin: &[],
            mastodon: Some(("ami@mastodon.example", false)),
            today: jiff::civil::date(2027, 12, 29),
        });
        assert!(proposed.codes.is_empty());
        assert!(
            proposed
                .no_code
                .as_deref()
                .is_some_and(|note| note.starts_with("Un mariage est en cours sur Mastodon")),
            "{:?}",
            proposed.no_code
        );
        let two = pompon(&[member("", FamilyRole::Spouse)], &[], false);
        // No wedding date known: married all the same, no date to change.
        assert_eq!(two.lines, ["Pompon et un lapin sont mariés."]);
        assert!(two.wed_date.is_empty());
        assert_eq!(
            two.leave.map(|leave| leave.note),
            Some(
                "Pompon quitte le terrier ; un lapin le garde, avec le nom de la famille."
                    .to_owned()
            )
        );
    }

    /// The tree: two generations above, two below, each level nested in
    /// the one before; names only, each family in brackets.
    #[test]
    fn family_tree() -> anyhow::Result<()> {
        let mut grain = kin(Relation::Child, "Grain", "du Trèfle");
        grain.left_burrow = true;
        grain.partner = "Plume".to_owned();
        let mut mure = kin(Relation::Grandchild, "Mûre", "");
        mure.via = "Grain".to_owned();
        let mut lin = kin(Relation::Grandchild, "Lin", "");
        lin.via = "Grain".to_owned();
        let lineage = [
            kin(Relation::Grandparent, "Noisette", "des Choux"),
            kin(Relation::Grandparent, "Réglisse", "des Choux"),
            kin(Relation::Grandparent, "Pomme", "du Thym"),
            kin(Relation::Parent, "Biscotte", "des Choux"),
            kin(Relation::Parent, "Flocon", "des Choux"),
            kin(Relation::Child, "Praline", ""),
            grain,
            mure,
            lin,
        ];
        let tree = pompon(&[member("Caramel", FamilyRole::Spouse)], &lineage, true).tree;
        assert_eq!(
            tree,
            [
                vec![
                    "Grands-parents : Noisette et Réglisse (des Choux), Pomme (du Thym)".to_owned()
                ],
                vec!["Parents : Biscotte et Flocon (des Choux)".to_owned()],
                vec!["Pompon et Caramel (des Carottes)".to_owned()],
                vec!["Lapereaux : Praline, Grain (parti du terrier)".to_owned()],
                vec!["Chez Grain et Plume (du Trèfle) : Mûre, Lin".to_owned()],
            ]
        );
        // Rendered as nested lists, well formed: the second level inside
        // the first item.
        let mut card = card("none", "", false, Answer::Other);
        card.family.tree = tree;
        let html = card.render()?;
        assert!(
            html.contains("<ul><li>Grands-parents : Noisette et Réglisse (des Choux), Pomme (du Thym)<ul><li>Parents"),
            "{html}"
        );
        assert!(
            html.contains("Mûre, Lin</li></ul></li></ul></li></ul></li></ul></li></ul>"),
            "{html}"
        );
        assert_eq!(html.matches("<ul>").count(), html.matches("</ul>").count());
        // Alone, without lineage: no tree.
        assert!(pompon(&[], &[], false).tree.is_empty());
        // An old kit, alone again: its parents still in its tree.
        let parents = [kin(Relation::Parent, "Biscotte", "")];
        assert_eq!(pompon(&[], &parents, false).tree.len(), 2);
        Ok(())
    }

    #[test]
    fn names_joined() {
        assert_eq!(
            and_list(&["A", "B", "C"], Lang::French.t("and")),
            "A, B et C"
        );
        assert_eq!(with_family("A", ""), "A");
        assert_eq!(shown(Lang::French, ""), "un lapin");
        assert_eq!(shown(Lang::English, " "), "a rabbit");
    }

    #[test]
    fn wedding_dates_typed() {
        let today = jiff::civil::date(2027, 12, 29);
        assert_eq!(
            typed_wed_date(" 2027-05-03 ", today),
            Some(jiff::civil::date(2027, 5, 3))
        );
        assert_eq!(typed_wed_date("2027-12-29", today), Some(today));
        assert_eq!(typed_wed_date("2005-01-01", today), Some(FIRST_WEDDING));
        for refused in [
            "",
            "2027-12-30",
            "2004-12-31",
            "1969-07-21",
            "2027-02-30",
            "3 mai 2027",
            "+002027-05-03",
            "27-05-03",
        ] {
            assert_eq!(typed_wed_date(refused, today), None, "{refused}");
        }
    }

    /// Every word of the part Family, of the meadow and of the roles
    /// translated (the msgids built in the code).
    #[test]
    fn family_words_translated() {
        for msgid in [
            "spouse",
            "parent",
            "kit",
            "of the family",
            "This rabbit",
            "and",
            "Family %(name)s",
            "Welcome a kit",
            "left the burrow",
            "Home of %(home)s: %(kits)s",
            "Grandparents: %(names)s",
            "Kits: %(names)s",
            "%(name)s has given no news for %(time)s.",
            "Stop waiting for %(name)s? This rabbit takes it out of its family; if it comes back, it will be in the family again.",
            "%(name)s has a heart beating for %(crush)s.",
            "Let this crush pass? The tie with %(name)s fades away.",
            "A crush has passed (%(name)s).",
            "Last meeting: %(when)s.",
            "No meeting yet.",
            "this evening",
            "yesterday evening",
            "Divorce?",
            "%(name)s leaves the burrow; %(spouse)s keeps it and the family name.",
            "Leave the burrow?",
            "%(name)s stays the kit of its parents in the family tree.",
            "Leave the family?",
            "The other rabbits are told.",
            "%(a)s and %(b)s are married.",
            "On %(date)s: %(wedding)s.",
            "Already married on Mastodon (with %(handle)s): a rabbit has one spouse only. To marry in the Warren, divorce first in the Mastodon row.",
            "A marriage is under way on Mastodon (with %(handle)s): a rabbit has one spouse only. To marry in the Warren, end it first in the Mastodon row.",
            "No family",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
    }

    /// A row rendered without the database: the role of this rabbit in
    /// the pairing, the news of the last one, a leave asked or not, and
    /// the answer.
    fn row(role: &str, news: &str, leave_pending: bool, answer: Answer) -> anyhow::Result<String> {
        Ok(card(role, news, leave_pending, answer).render()?)
    }

    /// The card of `row`: in English, a simple family of one other rabbit
    /// (the leave shown, with its note) when no pairing is on.
    fn card(role: &str, news: &str, leave_pending: bool, answer: Answer) -> Card {
        let lang = Lang::of_locale("en_US");
        let members = if role == "none" {
            vec![member("Lapin de Léa", FamilyRole::Member)]
        } else {
            Vec::new()
        };
        let family = family(&Facts {
            lang,
            name: "",
            members: &members,
            family_name: "",
            wed: None,
            kin: &[],
            mastodon: None,
            today: jiff::civil::date(2027, 12, 29),
        });
        Card {
            lang,
            csrf_token: "token".to_owned(),
            error: None,
            enabled: true,
            name: String::new(),
            speak_messages: false,
            alert_upgrade: true,
            alert_failure: true,
            alert_room: true,
            remote_help: false,
            helped: Vec::new(),
            npub: String::new(),
            print: String::new(),
            waiting_clock: false,
            members,
            family,
            silent: Vec::new(),
            crushes: Vec::new(),
            passed: Vec::new(),
            crushes_full: false,
            today: "2027-12-29".to_owned(),
            first_wedding: FIRST_WEDDING.to_string(),
            humans: Vec::new(),
            relays: Vec::new(),
            connected: 0,
            pairing_role: role.to_owned(),
            code: "abaisser-abandon-abdiquer-abeille".to_owned(),
            minutes_left: 9,
            slow: false,
            pairing_news: news.to_owned(),
            leave_pending,
            answer,
            max_name: MAX_NAME,
            humans_full: false,
            relays_full: false,
        }
    }

    /// One field accepts every code, whatever the family: the rabbit that
    /// gave it answers why not. A pairing on: neither code to give nor to
    /// accept, the code shown; a minute without an answer, the question of
    /// the version.
    #[test]
    fn one_field_for_every_code() -> anyhow::Result<()> {
        let note = "A code of marriage, birth or crush, given by another rabbit.";
        let married = row("none", "", false, Answer::Other)?;
        assert!(
            married.contains(note) && married.contains(r#"name="code""#),
            "{married}"
        );
        assert!(married.contains(r#"aria-describedby="warrenCodeNote""#));
        assert!(crate::i18n::has_french(note));
        for role in ["propose", "accept"] {
            let pairing = row(role, "", false, Answer::Other)?;
            assert!(
                !pairing.contains(r#"name="code""#) && !pairing.contains(r#"name="intent""#),
                "{role}"
            );
        }
        // A code under way: the card loaded again by itself, for the
        // answer of the other rabbit; none without a code.
        assert!(row("propose", "", false, Answer::Other)?.contains(r#"data-card-refresh="10""#));
        assert!(!row("none", "", false, Answer::Other)?.contains("data-card-refresh"));
        let still =
            "Still no answer: is the other rabbit on, connected, and in version 1.17 or later?";
        let mut slow = card("accept", "", false, Answer::Other);
        assert!(!slow.render()?.contains(still));
        slow.slow = true;
        assert!(slow.render()?.contains(still));
        assert!(crate::i18n::has_french(still));
        assert!(crate::i18n::has_french("Waiting for the other rabbit…"));
        Ok(())
    }

    /// The most kits comes from the parents in the burrow: with one kit
    /// each, a couple counts « up to 6 », a single parent « up to 7 ».
    #[test]
    fn most_kits_from_the_parents() {
        use FamilyRole::{Kit, Spouse};
        let couple = pompon(
            &[member("Caramel", Spouse), member("Praline", Kit)],
            &[],
            true,
        );
        assert!(
            couple
                .lines
                .iter()
                .any(|line| line == "Lapereaux : Praline (1, jusqu'à 6).")
        );
        let single = pompon(&[member("Praline", Kit)], &[], false);
        assert_eq!(single.lines, ["Lapereaux : Praline (1, jusqu'à 7)."]);
    }

    /// Deep in the meadow: folded, its summary names nobody; a crush and
    /// its button, a crush passed, a crush code for every rabbit (married
    /// too), none while another code waits, none past three crushes.
    #[test]
    fn meadow_folded_and_discreet() -> anyhow::Result<()> {
        let mut meadow = card("none", "", false, Answer::Other);
        meadow.crushes.push(Crush {
            key: KEY_A.to_owned(),
            text: "This rabbit has a heart beating for Noisette.".to_owned(),
            last: "No meeting yet.".to_owned(),
            question: "Let this crush pass? The tie with Noisette fades away.".to_owned(),
            who: "Noisette".to_owned(),
            asked: false,
        });
        meadow
            .passed
            .push("A crush has passed (Réglisse).".to_owned());
        let html = meadow.render()?;
        let summary = html
            .split_once("<summary class=\"note\">Deep in the meadow</summary>")
            .map(|(before, _)| before);
        assert!(
            summary.is_some_and(
                |before| !before.contains("Noisette") && !before.trim_end().ends_with("open>")
            ),
            "{html}"
        );
        assert!(
            html.contains(&format!(r#"data-action="let_pass" data-id="{KEY_A}""#)),
            "{html}"
        );
        // Each button named for a screen reader.
        assert!(
            html.contains(r#"Let this crush pass<span class="visually-hidden"> (Noisette)</span>"#),
            "{html}"
        );
        assert!(
            html.contains("A crush has passed (Réglisse).") && html.contains(r#"value="crush""#)
        );
        // A married rabbit too gives a crush code: a tie besides the family.
        let mut married = card("none", "", false, Answer::Other);
        married.members = vec![member("Caramel", FamilyRole::Spouse)];
        married.family = family(&Facts {
            lang: Lang::English,
            name: "Pompon",
            members: &married.members,
            family_name: "",
            wed: Some(jiff::civil::date(2026, 5, 3)),
            kin: &[],
            mastodon: None,
            today: jiff::civil::date(2027, 12, 29),
        });
        assert!(married.render()?.contains(r#"value="crush""#));
        // While a code waits, no second one.
        assert!(
            !card("propose", "", false, Answer::Other)
                .render()?
                .contains(r#"value="crush""#)
        );
        meadow.crushes_full = true;
        meadow.crushes[0].asked = true;
        meadow.answer = Answer::Asked;
        let html = meadow.render()?;
        assert!(!html.contains(r#"value="crush""#) && html.contains("Three crushes already"));
        assert!(!html.contains("data-action=\"let_pass\""));
        assert_eq!(html.matches("data-card-message").count(), 1, "{html}");
        for msgid in [
            "Deep in the meadow",
            "A crush is a quiet tie with a rabbit of another family. Every evening, around sunset, one ear of this rabbit quivers a little for its crush. The family sees nothing of it.",
            "Let this crush pass",
            "Give a crush code",
            "Three crushes already: let one pass first.",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    /// The roles in the table, « Stop waiting » for a member silent for
    /// three months, the rename of a couple with its date.
    #[test]
    fn roles_silence_and_rename() -> anyhow::Result<()> {
        let mut couple = card("none", "", false, Answer::Other);
        couple.members = vec![member("Caramel", FamilyRole::Spouse)];
        couple.family = family(&Facts {
            lang: Lang::English,
            name: "Pompon",
            members: &couple.members,
            family_name: "of the Carrots",
            wed: Some(jiff::civil::date(2027, 5, 3)),
            kin: &[],
            mastodon: None,
            today: jiff::civil::date(2027, 12, 29),
        });
        couple.silent.push(Silent {
            key: KEY_A.to_owned(),
            text: "Caramel has given no news for 3 months.".to_owned(),
            question: "Stop waiting for Caramel?".to_owned(),
            who: "Caramel".to_owned(),
            asked: false,
        });
        let html = couple.render()?;
        assert!(html.contains("<h4>Family of the Carrots</h4>"), "{html}");
        assert!(
            html.contains("<td>spouse</td>") && html.contains("<th>Role</th>"),
            "{html}"
        );
        assert!(
            html.contains(&format!(r#"data-action="forget" data-id="{KEY_A}""#)),
            "{html}"
        );
        assert!(
            html.contains(r#"Stop waiting<span class="visually-hidden"> (Caramel)</span>"#),
            "{html}"
        );
        assert!(
            html.contains(
                r#"name="wed_date" value="2027-05-03" min="2005-01-01" max="2027-12-29""#
            ),
            "{html}"
        );
        // The divorce says what it makes, beside its button and in its
        // confirmation.
        let note = "Pompon leaves the burrow; Caramel keeps it and the family name.";
        assert!(
            html.contains(&format!(
                r#"data-confirm="Divorce?" data-confirm-note="{note}""#
            )) && html.contains(&format!(r#"<p class="note">{note}</p>"#)),
            "{html}"
        );
        assert!(
            html.contains(r#"name="family_name" value="of the Carrots""#),
            "{html}"
        );
        assert!(html.contains("Change the name or the date") && html.contains(r#"value="kit""#));
        assert!(!html.contains(r#"value="marry""#));
        for msgid in [
            "Role",
            "Stop waiting",
            "Family tree",
            "Change the name",
            "Change the name or the date",
            "Family name",
            "Wedding date",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    /// The alerts and the remote help save themselves, as the other
    /// switches of the row, in a group named for screen readers; the row
    /// off, they are hidden and kept as they are when the row is saved.
    #[test]
    fn alerts_and_remote_help_only_row_on() -> anyhow::Result<()> {
        let on = row("none", "", false, Answer::Other)?;
        assert!(
            on.contains(r#"role="group" aria-labelledby="warrenAlerts""#),
            "{on}"
        );
        for name in [
            "alert_upgrade",
            "alert_failure",
            "alert_room",
            "remote_help",
        ] {
            assert!(
                on.contains(&format!(r#"name="{name}" data-autosave"#)),
                "{name}"
            );
        }
        let mut off = card("none", "", false, Answer::Other);
        off.enabled = false;
        let off = off.render()?;
        let note = "Turn on the Warren row to receive the alerts and allow the remote help.";
        assert!(off.contains(note) && crate::i18n::has_french(note));
        assert!(!off.contains("warrenAlerts") && !off.contains("Allow the remote help"));
        // Ticked (alerts), unticked (remote help): only the ticked ones sent.
        for name in ["alert_upgrade", "alert_failure", "alert_room"] {
            assert!(
                off.contains(&format!(
                    r#"<input type="hidden" name="{name}" value="on">"#
                )),
                "{name}"
            );
        }
        assert!(!off.contains(r#"name="remote_help""#));
        for msgid in [
            "Alerts to send",
            "When a new version of nabz comes out",
            "When a service of the rabbit keeps stopping",
            "When the air of the room is too dry or too humid (Room row)",
        ] {
            assert!(crate::i18n::has_french(msgid), "{msgid}");
        }
        Ok(())
    }

    /// A lasting state (the code shown, the news of a pairing, the leave
    /// asked) is the message of the card only when it answers the action
    /// just done: after another action (a relay added, the switch), the
    /// focus stays on that action's control and "Saved." is said (nabz.js).
    #[test]
    fn lasting_states_marked_only_as_an_answer() -> anyhow::Result<()> {
        let marked = |html: &str| html.matches("data-card-message").count();
        for (answer, code, leave) in [
            (Answer::Shown, 1, 0),
            (Answer::Pairing, 1, 0),
            (Answer::Asked, 0, 1),
            (Answer::Other, 0, 0),
        ] {
            for role in ["propose", "accept"] {
                assert_eq!(
                    marked(&row(role, "", false, answer)?),
                    code,
                    "{role} {answer:?}"
                );
            }
            assert_eq!(
                marked(&row("none", "Married!", false, answer)?),
                code,
                "news {answer:?}"
            );
            assert_eq!(
                marked(&row("none", "", true, answer)?),
                leave,
                "leave {answer:?}"
            );
        }
        assert_eq!(Answer::of_action("propose"), Answer::Pairing);
        assert_eq!(Answer::of_action("accept"), Answer::Pairing);
        for action in ["leave", "forget", "let_pass"] {
            assert_eq!(Answer::of_action(action), Answer::Asked, "{action}");
        }
        for action in [
            "settings",
            "cancel",
            "add_relay",
            "set_admin",
            "set_alerts",
            "",
        ] {
            assert_eq!(Answer::of_action(action), Answer::Other, "{action}");
        }
        Ok(())
    }

    /// As every row: no change without the CSRF token of the session, nor
    /// from another site (refused before the database is reached).
    #[tokio::test]
    async fn csrf_like_the_other_cards() -> anyhow::Result<()> {
        use crate::app::tests::TestApp;
        use axum::body::Body;
        use axum::http::StatusCode;
        use axum::http::header::{CONTENT_TYPE, COOKIE, HOST, ORIGIN};
        let test = TestApp::new(|_| {})?;
        let (cookie, token) = test.login()?;
        let post = |origin: &str, body: String| {
            axum::extract::Request::post("/nabwarrend/settings")
                .header(HOST, "lapin.local")
                .header(ORIGIN, origin)
                .header(COOKIE, &cookie)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
        };
        let leave = "action=leave";
        for request in [
            post("http://lapin.local", leave.to_owned())?,
            post(
                "http://lapin.local",
                format!("csrfmiddlewaretoken=forged&{leave}"),
            )?,
            post(
                "http://evil.example",
                format!("csrfmiddlewaretoken={token}&{leave}"),
            )?,
        ] {
            assert_eq!(test.send(request).await?.status(), StatusCode::FORBIDDEN);
        }
        Ok(())
    }

    /// The row with the database (in French, the language of a new
    /// rabbit): settings, codes, people, relays, and what nabz writes shown.
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn warren_card() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_garenne").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_garenne");
        })?;
        const CARD: &str = "/nabwarrend/settings";
        let post = |fields: &'static [(&'static str, &'static str)]| test.post_form(CARD, fields);
        // Off: no code.
        let card = body_text(post(&[("action", "propose")]).await?).await?;
        assert!(card.contains("abord la Garenne"), "{card}");
        body_text(
            post(&[
                ("action", "settings"),
                ("enabled", "on"),
                ("name", "Lapin de Léa"),
            ])
            .await?,
        )
        .await?;
        // A code without what it makes: refused.
        let card = body_text(post(&[("action", "propose")]).await?).await?;
        assert!(card.contains("Valeur invalide"), "{card}");
        let card = body_text(post(&[("action", "propose"), ("intent", "kit")]).await?).await?;
        let code: String = db
            .query_one("SELECT pairing_code FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(
            typed_code(&code).is_some() && card.contains(&code),
            "{card}"
        );
        let intent: String = db
            .query_one("SELECT pairing_intent FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(intent, "kit");
        // Accept a code typed loosely.
        body_text(
            post(&[
                ("action", "accept"),
                ("code", "Abaisser abandon abdiquer ABEILLE"),
            ])
            .await?,
        )
        .await?;
        let row = db
            .query_one(
                "SELECT pairing_role, pairing_code FROM nabwarrend_config",
                &[],
            )
            .await?;
        assert_eq!(
            (row.try_get::<_, String>(0)?, row.try_get::<_, String>(1)?),
            (
                "accept".to_owned(),
                "abaisser-abandon-abdiquer-abeille".to_owned()
            )
        );
        let card = body_text(post(&[("action", "accept"), ("code", "carotte")]).await?).await?;
        assert!(card.contains("quatre mots de la liste"), "{card}");
        body_text(post(&[("action", "cancel")]).await?).await?;
        // In a family (written by nabz): a code accepted all the same (a
        // crush, perhaps: the other rabbit decides).
        db.batch_execute(
            "UPDATE nabwarrend_config SET public_key = repeat('a', 64); \
             INSERT INTO nabwarrend_member VALUES (repeat('a', 64), 'Moi', true, 1), \
             (repeat('b', 64), 'Lapin de Tom', true, 2), (repeat('c', 64), 'Parti', false, 3)",
        )
        .await?;
        body_text(
            post(&[
                ("action", "accept"),
                ("code", "abaisser abandon abdiquer abeille"),
            ])
            .await?,
        )
        .await?;
        let role: String = db
            .query_one("SELECT pairing_role FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert_eq!(role, "accept");
        let card = body_text(post(&[("action", "cancel")]).await?).await?;
        assert!(card.contains("Une famille d&#39;avant la 1.17"), "{card}");
        // The key of the rabbit at the top of the row, with its button.
        let own = npub(&"a".repeat(64)).unwrap_or_default();
        assert!(
            card.contains(&format!("data-copy=\"{own}\"")) && card.contains(">Copier<"),
            "{card}"
        );
        assert!(
            card.contains("Lapin de Tom") && !card.contains("Parti") && !card.contains(">Moi<"),
            "{card}"
        );
        // The prints, the same as on the other rabbits; a code to give.
        let tom = print(&"b".repeat(64)).unwrap_or_default();
        assert!(
            card.contains(&tom) && card.contains(r#"value="marry""#),
            "{card}"
        );
        // Eight rabbits: no code to give; the network time awaited.
        db.batch_execute(
            "INSERT INTO nabwarrend_member SELECT repeat(d, 64), 'Lapin ' || d, true, 4 \
             FROM unnest(array['d', 'e', '0', '1', '2', '3']) AS d; \
             UPDATE nabwarrend_config SET waiting_clock = true",
        )
        .await?;
        let card = body_text(post(&[("action", "cancel")]).await?).await?;
        assert!(!card.contains(r#"value="marry""#), "{card}");
        assert!(
            card.contains("La famille est complète (8 lapins)."),
            "{card}"
        );
        assert!(card.contains("En attente de l&#39;heure"), "{card}");
        // People and relays.
        let card = body_text(
            post(&[
                ("action", "add_human"),
                ("name", "Léa"),
                (
                    "key",
                    "npub180cvv07tjdrrgpa0j7j7tmnyl2yr6yr7l8j4s3evf6u64th6gkwsyjh6w6",
                ),
            ])
            .await?,
        )
        .await?;
        assert!(card.contains("Léa"), "{card}");
        // Her box: off when added, then ticked (the switch sends « on »),
        // then unticked (nothing sent).
        let lea: i32 = db
            .query_one("SELECT id FROM nabwarrend_human WHERE name = 'Léa'", &[])
            .await?
            .try_get(0)?;
        let admin = || async {
            db.query_one("SELECT admin FROM nabwarrend_human WHERE id = $1", &[&lea])
                .await?
                .try_get::<_, bool>(0)
        };
        assert!(!admin().await?);
        assert!(
            card.contains("Peut redémarrer et éteindre le lapin"),
            "{card}"
        );
        let id = lea.to_string();
        let tick = [
            ("action", "set_admin"),
            ("id", id.as_str()),
            ("admin", "on"),
        ];
        body_text(test.post_form(CARD, &tick).await?).await?;
        assert!(admin().await?);
        let untick = [("action", "set_admin"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &untick).await?).await?;
        assert!(!admin().await?);
        // Her other box, the alerts (1.15): the same, and alone.
        let alerts = || async {
            db.query_one("SELECT alerts FROM nabwarrend_human WHERE id = $1", &[&lea])
                .await?
                .try_get::<_, bool>(0)
        };
        assert!(!alerts().await?);
        assert!(card.contains("Reçoit les alertes"), "{card}");
        let tick = [
            ("action", "set_alerts"),
            ("id", id.as_str()),
            ("alerts", "on"),
        ];
        body_text(test.post_form(CARD, &tick).await?).await?;
        assert!(alerts().await? && !admin().await?);
        let untick = [("action", "set_alerts"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &untick).await?).await?;
        assert!(!alerts().await?);
        // The alerts ticked and the remote help off by default; the
        // settings saved change them all, the remote help shown once done.
        let boxes = || async {
            let row = db
                .query_one(
                    "SELECT alert_upgrade, alert_failure, alert_room, remote_help \
                     FROM nabwarrend_config",
                    &[],
                )
                .await?;
            Ok::<_, tokio_postgres::Error>([
                row.try_get::<_, bool>(0)?,
                row.try_get(1)?,
                row.try_get(2)?,
                row.try_get(3)?,
            ])
        };
        // The settings saved above, without these boxes (a browser sends
        // nothing for a box unticked): all off. Their defaults (alerts
        // ticked, remote help off) are those of migrate.rs.
        assert_eq!(boxes().await?, [false; 4]);
        assert!(!card.contains("Dernières aides"), "{card}");
        body_text(
            post(&[
                ("action", "settings"),
                ("enabled", "on"),
                ("name", "Lapin de Léa"),
                ("alert_room", "on"),
                ("remote_help", "on"),
            ])
            .await?,
        )
        .await?;
        assert_eq!(boxes().await?, [false, false, true, true]);
        db.batch_execute(
            "INSERT INTO nabwarrend_help (person, action) VALUES ('Tom', 'upgrade'), \
             ('Tom', 'nabd-rs'), ('Tom', 'journal')",
        )
        .await?;
        let card = body_text(post(&[("action", "cancel")]).await?).await?;
        let upgrade = card.find("Mise à jour lancée, par Tom");
        let restart = card.find("Lumières, oreilles et sons relancés, par Tom");
        assert!(
            card.contains("Dernières erreurs envoyées, par Tom"),
            "{card}"
        );
        assert!(
            restart.is_some() && upgrade.is_some() && restart < upgrade,
            "{card}"
        );
        // Removed, her messages not said yet go with her (her said ones
        // and the card's stay).
        let key: String = db
            .query_one(
                "SELECT public_key::text FROM nabwarrend_human WHERE id = $1",
                &[&lea],
            )
            .await?
            .try_get(0)?;
        let asked_by = format!("nostr:{key}");
        db.execute(
            "INSERT INTO nabmessagesd_scheduled (text, at, asked_by, said) VALUES \
             ('À dire', now() + interval '1 day', $1, false), ('Dit', now(), $1, true), \
             ('Carte', now() + interval '1 day', 'web', false)",
            &[&asked_by],
        )
        .await?;
        let remove = [("action", "remove_human"), ("id", id.as_str())];
        body_text(test.post_form(CARD, &remove).await?).await?;
        let left: Vec<String> = db
            .query(
                "SELECT text::text FROM nabmessagesd_scheduled ORDER BY id",
                &[],
            )
            .await?
            .iter()
            .map(|row| row.try_get(0))
            .collect::<Result<_, _>>()?;
        assert_eq!(left, ["Dit", "Carte"]);
        let card = body_text(
            post(&[
                ("action", "add_human"),
                ("name", "Eve"),
                ("key", "npub1nimporte"),
            ])
            .await?,
        )
        .await?;
        assert!(card.contains("npub1"), "{card}");
        let card =
            body_text(post(&[("action", "add_relay"), ("url", "wss://nos.lol")]).await?).await?;
        assert!(card.contains("Déjà dans la liste."), "{card}");
        let card =
            body_text(post(&[("action", "add_relay"), ("url", "https://x.org")]).await?).await?;
        assert!(card.contains("wss://"), "{card}");
        body_text(post(&[("action", "leave")]).await?).await?;
        let leave: bool = db
            .query_one("SELECT leave_requested FROM nabwarrend_config", &[])
            .await?
            .try_get(0)?;
        assert!(leave);
        Ok(())
    }

    /// The family of 1.17 with the database (data made up, as nabz would
    /// write them): roles, wedding, tree, a member silent, a crush, a
    /// rabbit married on Mastodon, and the requests of the row (all the
    /// dates in milliseconds).
    #[tokio::test]
    #[ignore = "needs PostgreSQL: test-web.sh"]
    async fn warren_family() -> anyhow::Result<()> {
        use crate::app::tests::{TestApp, body_text};
        let base = std::env::var("NABWEB_TEST_DATABASE")?;
        let mut db = crate::migrate::tests::scratch_database("nabz_carte_famille").await?;
        crate::migrate::migrate(&mut db).await?;
        let test = TestApp::new(|settings| {
            settings.database = format!("{base} dbname=nabz_carte_famille");
        })?;
        const CARD: &str = "/nabwarrend/settings";
        // Pompon and Caramel, married on 2026-05-03 (noon UTC); Praline at
        // home; Caramel silent for 100 days; a grandparent; a crush.
        db.batch_execute(
            "UPDATE nabwarrend_config SET enabled = true, name = 'Pompon', public_key = repeat('a', 64), \
             family_name = 'des Carottes', wed_at = 1777809600000; \
             INSERT INTO nabwarrend_member VALUES (repeat('a', 64), 'Pompon', true, 1, 'me'), \
             (repeat('b', 64), 'Caramel', true, 2, 'spouse'), (repeat('c', 64), 'Praline', true, 3, 'kit'); \
             CREATE FUNCTION pg_temp.ms(interval) RETURNS bigint \
             AS 'SELECT (extract(epoch FROM now() - $1) * 1000)::bigint' LANGUAGE sql; \
             INSERT INTO nabwarrend_record VALUES (repeat('b', 64), '{\"v\":1}', \
             pg_temp.ms('100 days')), (repeat('c', 64), '{\"v\":1}', pg_temp.ms('0 s')); \
             INSERT INTO nabwarrend_kin (relation, name, family_name, at) VALUES \
             ('grandparent', 'Noisette', 'des Choux', 1), ('child', 'Praline', 'des Carottes', 2); \
             INSERT INTO nabwarrend_crush (public_key, name, family_name, since, last_meadow) VALUES \
             (repeat('d', 64), 'Réglisse', 'du Thym', pg_temp.ms('9 days'), pg_temp.ms('0 s')); \
             INSERT INTO nabwarrend_crush (public_key, name, since, passed_at) VALUES \
             (repeat('e', 64), 'Mûre', pg_temp.ms('40 days'), pg_temp.ms('1 day')), \
             (repeat('f', 64), 'Ancien', pg_temp.ms('40 days'), pg_temp.ms('8 days'))",
        )
        .await?;
        let card = body_text(test.get(CARD).await?).await?;
        for shown in [
            "<h4>Famille des Carottes</h4>",
            "Pompon et Caramel, mariés depuis le 3 mai 2026.",
            "Lapereaux : Praline (1, jusqu&#39;à 6).",
            "<td>conjoint</td>",
            "<td>lapereau</td>",
            "Caramel ne donne plus de nouvelles depuis 3\u{a0}mois",
            "Accueillir un lapereau",
            "Grands-parents : Noisette (des Choux)<ul><li>Pompon et Caramel (des Carottes)",
            "Pompon a le cœur qui bat pour Réglisse du Thym.",
            "Dernier rendez-vous : ce soir.",
            "Un béguin est passé (Mûre).",
            "Pompon quitte le terrier ; Caramel le garde, avec les lapereaux et le nom de la famille.",
        ] {
            assert!(card.contains(shown), "{shown}: {card}");
        }
        assert!(
            !card.contains("Ancien") && !card.contains("Demander en mariage"),
            "{card}"
        );
        // « Stop waiting », « Let this crush pass »: the key asked, only of
        // a member present or a crush not passed.
        let b = "b".repeat(64);
        let d = "d".repeat(64);
        let e = "e".repeat(64);
        let card = body_text(
            test.post_form(CARD, &[("action", "forget"), ("id", &b)])
                .await?,
        )
        .await?;
        assert!(card.contains("Demandé : ce sera fait"), "{card}");
        body_text(
            test.post_form(CARD, &[("action", "let_pass"), ("id", &d)])
                .await?,
        )
        .await?;
        for refused in [
            [("action", "forget"), ("id", "a".repeat(64).as_str())],
            [("action", "forget"), ("id", "pas une clé")],
            [("action", "let_pass"), ("id", e.as_str())],
        ] {
            let card = body_text(test.post_form(CARD, &refused).await?).await?;
            assert!(card.contains("Valeur invalide"), "{refused:?}");
        }
        let requests = db
            .query_one(
                "SELECT forget_request::text, let_pass_request::text FROM nabwarrend_config",
                &[],
            )
            .await?;
        assert_eq!(
            (
                requests.try_get::<_, String>(0)?,
                requests.try_get::<_, String>(1)?
            ),
            (b.clone(), d.clone())
        );
        // A crush code, three crushes already: refused.
        db.batch_execute(
            "INSERT INTO nabwarrend_crush (public_key, name, since) VALUES \
             (repeat('1', 64), 'X', 1), (repeat('2', 64), 'Y', 2)",
        )
        .await?;
        let card = body_text(
            test.post_form(CARD, &[("action", "propose"), ("intent", "crush")])
                .await?,
        )
        .await?;
        assert!(card.contains("Déjà trois béguins"), "{card}");
        // The name and the date, asked to nabz (which alone writes
        // family_name and wed_at): no date asked when its day is the same,
        // a date before 2005 or to come refused, an empty name refused.
        let wed = || async {
            db.query_one(
                "SELECT family_name_request::text, wed_at_request, family_name::text, wed_at \
                 FROM nabwarrend_config",
                &[],
            )
            .await
            .and_then(|row| {
                Ok((
                    row.try_get::<_, String>(0)?,
                    row.try_get::<_, Option<i64>>(1)?,
                    row.try_get::<_, String>(2)?,
                    row.try_get::<_, Option<i64>>(3)?,
                ))
            })
        };
        body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "family"),
                    ("family_name", "du Trèfle"),
                    ("wed_date", "2026-05-03"),
                ],
            )
            .await?,
        )
        .await?;
        assert_eq!(
            wed().await?,
            (
                "du Trèfle".to_owned(),
                None,
                "des Carottes".to_owned(),
                Some(1_777_809_600_000)
            )
        );
        // Asked, not done yet: the card shows what was asked.
        let card = body_text(test.get(CARD).await?).await?;
        assert!(card.contains("<h4>Famille du Trèfle</h4>"), "{card}");
        body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "family"),
                    ("family_name", "du Trèfle"),
                    ("wed_date", "2026-05-04"),
                ],
            )
            .await?,
        )
        .await?;
        let moved = wed().await?;
        assert!(
            moved
                .1
                .is_some_and(|at| at > 1_777_809_600_000 && at < 1_777_809_600_000 + 86_400_000)
                && moved.3 == Some(1_777_809_600_000),
            "{moved:?}"
        );
        assert!(
            body_text(test.get(CARD).await?)
                .await?
                .contains(r#"name="wed_date" value="2026-05-04""#)
        );
        // The name and the day of before again: the requests taken back.
        body_text(
            test.post_form(
                CARD,
                &[
                    ("action", "family"),
                    ("family_name", "des Carottes"),
                    ("wed_date", "2026-05-03"),
                ],
            )
            .await?,
        )
        .await?;
        assert_eq!(
            wed().await?,
            (
                String::new(),
                None,
                "des Carottes".to_owned(),
                Some(1_777_809_600_000)
            )
        );
        for refused in ["2999-01-01", "2004-12-31", "1969-07-21"] {
            let card = body_text(
                test.post_form(
                    CARD,
                    &[
                        ("action", "family"),
                        ("family_name", "du Trèfle"),
                        ("wed_date", refused),
                    ],
                )
                .await?,
            )
            .await?;
            assert!(
                card.contains("La date du mariage est entre le 1er janvier 2005"),
                "{refused}: {card}"
            );
            assert_eq!(wed().await?.0, "", "{refused}");
        }
        let card = body_text(
            test.post_form(CARD, &[("action", "family"), ("family_name", " ")])
                .await?,
        )
        .await?;
        assert!(card.contains("Un nom fait de 1 à"), "{card}");
        // Alone, married on Mastodon: no code of marriage here, and where
        // to divorce.
        db.batch_execute(
            "DELETE FROM nabwarrend_member WHERE role <> 'me'; DELETE FROM nabwarrend_kin; \
             DELETE FROM nabmastodond_config; \
             INSERT INTO nabmastodond_config (id, instance, spouse_handle, spouse_pairing_state) \
             VALUES (1, 'mastodon.example', 'ami@mastodon.example', 'married')",
        )
        .await?;
        let card = body_text(test.get(CARD).await?).await?;
        assert!(
            card.contains("Déjà marié sur Mastodon (avec ami@mastodon.example)")
                && card.contains("divorcez d&#39;abord dans la ligne Mastodon"),
            "{card}"
        );
        assert!(
            !card.contains(r#"value="marry""#) && card.contains(r#"name="code""#),
            "{card}"
        );
        Ok(())
    }
}
