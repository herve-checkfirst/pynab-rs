//! The kin of a rabbit (1.17): the roles in its family, the family name,
//! its lineage, the answer to a code, all read from the records (its own
//! and those received). Pure functions, tested without the network: every
//! rabbit computes them the same way from the same records.
//!
//! A role needs the word of both sides: a couple, both records naming
//! each other (or a spouse of 1.16, without a record: one side is enough);
//! a kit, its record naming its parents and the record of one of them
//! attesting it. A claim alone gives « of the family ».

use std::collections::BTreeMap;

use nabpresence::warren::{FamilyRole, MAX_GRANDCHILDREN, MAX_KIN, Relation, family_names};
use nostr::prelude::PublicKey;

use super::protocol::{FamilyName, Members, Record, Status, Why, key_of};

/// A record received, and when it was signed (s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    pub record: Record,
    pub signed_at: u64,
}

/// What a rabbit knows to compute its kin.
pub struct View<'a> {
    pub me: PublicKey,
    /// Its own record.
    pub own: &'a Record,
    /// The records received (its own not among them).
    pub records: &'a BTreeMap<PublicKey, Received>,
    /// The rabbits in the family, this one included.
    pub admitted: &'a [PublicKey],
}

/// The keys written in `hexes`, those that do not read left out.
fn keys_of(hexes: &[String]) -> Vec<PublicKey> {
    hexes.iter().filter_map(|hex| key_of(hex)).collect()
}

impl View<'_> {
    fn present(&self, key: &PublicKey) -> bool {
        self.admitted.contains(key)
    }

    fn family_of(&self, key: &PublicKey) -> Option<&super::protocol::RecordFamily> {
        self.records.get(key)?.record.family.as_ref()
    }

    /// The spouse of this rabbit: named by its record, in the family, and
    /// naming it back (or without a record: a rabbit of 1.16).
    pub fn spouse(&self) -> Option<PublicKey> {
        let named = key_of(self.own.family.as_ref()?.spouse.as_deref()?)?;
        if named == self.me || !self.present(&named) {
            return None;
        }
        let agrees = match self.records.get(&named) {
            None => true,
            Some(received) => {
                received
                    .record
                    .family
                    .as_ref()
                    .and_then(|family| family.spouse.as_deref())
                    .and_then(key_of)
                    == Some(self.me)
            }
        };
        agrees.then_some(named)
    }

    /// The parents this rabbit names (its birth).
    pub fn parents(&self) -> Vec<PublicKey> {
        self.own
            .family
            .as_ref()
            .map(|family| keys_of(&family.parents))
            .unwrap_or_default()
    }

    /// The kits this rabbit attests.
    fn attested(&self) -> Vec<PublicKey> {
        self.own
            .family
            .as_ref()
            .map(|family| keys_of(&family.kits))
            .unwrap_or_default()
    }

    /// Is `member` a kit of this rabbit: it names this rabbit among its
    /// parents, and this rabbit or its spouse attests it.
    fn is_kit(&self, member: &PublicKey, spouse: Option<PublicKey>) -> bool {
        let names_me = self
            .family_of(member)
            .is_some_and(|family| keys_of(&family.parents).contains(&self.me));
        let attested = self.attested().contains(member)
            || spouse
                .and_then(|spouse| self.family_of(&spouse))
                .is_some_and(|family| keys_of(&family.kits).contains(member));
        names_me && attested
    }

    /// Is `member` a parent of this rabbit: named so, and one of its
    /// parents in the family attests it.
    fn is_parent(&self, member: &PublicKey) -> bool {
        let parents = self.parents();
        parents.contains(member)
            && parents.iter().any(|parent| {
                self.present(parent)
                    && self
                        .family_of(parent)
                        .is_some_and(|family| keys_of(&family.kits).contains(&self.me))
            })
    }

    /// The role of each rabbit in the family, seen from this one.
    pub fn roles(&self) -> BTreeMap<PublicKey, FamilyRole> {
        let spouse = self.spouse();
        self.admitted
            .iter()
            .map(|member| {
                let role = if *member == self.me {
                    FamilyRole::Me
                } else if Some(*member) == spouse {
                    FamilyRole::Spouse
                } else if self.is_parent(member) {
                    FamilyRole::Parent
                } else if self.is_kit(member, spouse) {
                    FamilyRole::Kit
                } else {
                    FamilyRole::Member
                };
                (*member, role)
            })
            .collect()
    }

    /// The family name: the last written by this rabbit, its spouse or
    /// its parents in the burrow (at the same time, the greater text).
    pub fn family_name(&self) -> Option<FamilyName> {
        let roles = self.roles();
        let writers = roles
            .iter()
            .filter(|(_, role)| matches!(role, FamilyRole::Spouse | FamilyRole::Parent))
            .filter_map(|(key, _)| self.family_of(key)?.name.as_ref());
        self.own
            .family
            .as_ref()
            .and_then(|family| family.name.as_ref())
            .into_iter()
            .chain(writers)
            .max_by(|a, b| (a.at, &a.text).cmp(&(b.at, &b.text)))
            .cloned()
    }

    /// The situation of this rabbit, told when it accepts a code.
    pub fn status(&self, married_on_mastodon: bool) -> Status {
        let roles = self.roles();
        let has = |wanted: FamilyRole| roles.values().any(|role| *role == wanted);
        if married_on_mastodon {
            Status::Mastodon
        } else if has(FamilyRole::Spouse) || has(FamilyRole::Kit) {
            Status::Founder
        } else if has(FamilyRole::Parent) {
            Status::Nest
        } else if self.admitted.len() > 1 {
            Status::Simple
        } else if !self.parents().is_empty() {
            Status::Grown
        } else {
            Status::Free
        }
    }

    /// Its lineage, names only ([`MAX_KIN`] rows at most): grandparents,
    /// parents, kits (and whether they left the burrow), grandchildren.
    pub fn lineage(&self, members: &Members) -> Vec<KinRow> {
        let mut rows = Vec::new();
        let lineage = self.own.lineage.clone().unwrap_or_default();
        let born = lineage.born.unwrap_or_default();
        for name in &born.grandparents {
            rows.push(KinRow::new(Relation::Grandparent, None, name));
        }
        let parents = self.parents();
        for (index, name) in born.parents.iter().enumerate() {
            let mut row = KinRow::new(Relation::Parent, parents.get(index).copied(), name);
            row.family_name.clone_from(&born.family);
            rows.push(row);
        }
        let children = self
            .own
            .own
            .as_ref()
            .map(|own| own.children.clone())
            .unwrap_or_default();
        for child in children.iter().rev() {
            let key = key_of(&child.key);
            let name = key
                .and_then(|key| members.get(&key))
                .map_or(child.name.as_str(), |entry| entry.name.as_str());
            let mut row = KinRow::new(Relation::Child, key, name);
            row.at = child.at;
            row.left_burrow = key.is_none_or(|key| !self.present(&key));
            let theirs = key
                .and_then(|key| self.records.get(&key))
                .and_then(|received| received.record.lineage.clone());
            if let Some(theirs) = theirs.filter(|_| row.left_burrow) {
                row.partner = theirs.spouse;
                row.family_name = theirs.family;
                for grandchild in theirs.children.iter().rev().take(MAX_GRANDCHILDREN) {
                    let mut little = KinRow::new(Relation::Grandchild, None, &grandchild.name);
                    little.via.clone_from(&row.name);
                    little.at = grandchild.at;
                    rows.push(little);
                }
            }
            rows.push(row);
        }
        rows.truncate(MAX_KIN);
        rows
    }
}

/// A row of the lineage (`nabwarrend_kin`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KinRow {
    pub relation: Relation,
    /// Parents and kits only.
    pub key: Option<PublicKey>,
    pub name: String,
    pub family_name: String,
    /// The spouse of a kit that left.
    pub partner: String,
    /// The kit of a grandchild.
    pub via: String,
    /// A kit that left the burrow.
    pub left_burrow: bool,
    /// Its birth (ms), when known.
    pub at: u64,
}

impl KinRow {
    fn new(relation: Relation, key: Option<PublicKey>, name: &str) -> KinRow {
        KinRow {
            relation,
            key,
            name: name.to_owned(),
            family_name: String::new(),
            partner: String::new(),
            via: String::new(),
            left_burrow: false,
            at: 0,
        }
    }
}

/// A family name drawn for a new couple, from `seed` (bytes of a key:
/// random enough), in French or not.
pub fn draw_name(seed: &[u8], french: bool) -> &'static str {
    let names = family_names(french);
    names[usize::from(seed.first().copied().unwrap_or(0)) % names.len()]
}

/// What the code given makes, the proposer's side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proposer {
    pub intent: nabpresence::warren::Intent,
    /// Its own situation ([`View::status`]).
    pub status: Status,
    /// It has a spouse (a single parent has none).
    pub couple: bool,
    /// Its family has [`nabpresence::warren::MAX_MEMBERS`] rabbits.
    pub full: bool,
    /// It has [`nabpresence::warren::MAX_CRUSHES`] crushes.
    pub crushes_full: bool,
}

/// The rabbit that typed the code, as it told itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asker {
    /// None: a `join` without status, a rabbit of 1.16.
    pub status: Option<Status>,
    pub crushes_full: bool,
    /// It is of the family of the proposer already.
    pub kin: bool,
    /// It is a crush of the proposer already.
    pub crush: bool,
}

/// The answer of the proposer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// A couple: `welcome` with `tie: spouse`.
    Spouse,
    /// A birth: `welcome` with `tie: kit`.
    Kit,
    /// A member of a simple family, as in 1.16: `welcome` without a tie.
    Simple,
    Crush,
    Full,
    No(Why),
}

/// The decision of the proposer, cell by cell (docs/protocole-garenne.md,
/// « Le mariage depuis la 1.17 »).
pub fn decide(proposer: &Proposer, asker: &Asker) -> Decision {
    use nabpresence::warren::Intent;
    if asker.kin {
        return Decision::No(Why::Kin);
    }
    let free = matches!(asker.status, None | Some(Status::Free | Status::Grown));
    let married = matches!(asker.status, Some(Status::Founder | Status::Mastodon));
    match proposer.intent {
        Intent::Crush => match asker.status {
            None => Decision::No(Why::Old),
            Some(_) if asker.crush => Decision::Crush,
            Some(_) if proposer.crushes_full || asker.crushes_full => Decision::No(Why::Crushes),
            Some(_) => Decision::Crush,
        },
        Intent::Marry => {
            if proposer.couple || proposer.status == Status::Mastodon {
                Decision::No(Why::Married)
            } else if proposer.status == Status::Simple {
                if free {
                    if proposer.full {
                        Decision::Full
                    } else {
                        Decision::Simple
                    }
                } else {
                    Decision::No(Why::Busy)
                }
            } else if married {
                Decision::No(Why::Married)
            } else if !(free || asker.status == Some(Status::Nest)) {
                Decision::No(Why::Busy)
            } else if proposer.full && proposer.status != Status::Nest {
                // A kit that marries leaves its burrow: a new family.
                Decision::Full
            } else {
                Decision::Spouse
            }
        }
        Intent::Kit => {
            if proposer.status != Status::Founder {
                Decision::No(Why::Busy)
            } else if matches!(asker.status, Some(Status::Grown | Status::Nest)) {
                Decision::No(Why::Adoption)
            } else if married {
                Decision::No(Why::Married)
            } else if !matches!(asker.status, None | Some(Status::Free)) {
                Decision::No(Why::Busy)
            } else if proposer.full {
                Decision::Full
            } else {
                Decision::Kit
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::warren::protocol::{Birth, Child, Entry, Lineage, Own, OwnChild, RecordFamily};
    use nabpresence::warren::Intent;
    use nostr::prelude::Keys;

    fn key() -> PublicKey {
        Keys::generate().public_key()
    }

    fn record(spouse: Option<PublicKey>, kits: &[PublicKey], parents: &[PublicKey]) -> Record {
        Record {
            family: Some(RecordFamily {
                spouse: spouse.map(|key| key.to_hex()),
                wed_at: None,
                name: None,
                kits: kits.iter().map(PublicKey::to_hex).collect(),
                parents: parents.iter().map(PublicKey::to_hex).collect(),
            }),
            ..Record::default()
        }
    }

    fn received(record: Record) -> Received {
        Received {
            record,
            signed_at: 1,
        }
    }

    fn named(record: Record, text: &str, at: u64) -> Record {
        let mut record = record;
        if let Some(family) = &mut record.family {
            family.name = Some(FamilyName {
                text: text.to_owned(),
                at,
            });
        }
        record
    }

    #[test]
    fn couple_needs_both_records() {
        let (anis, bao, cyr) = (key(), key(), key());
        let admitted = [anis, bao, cyr];
        let own = record(Some(bao), &[], &[]);
        // Bao of 1.16, without a record: one side is enough.
        let none = BTreeMap::new();
        let view = View {
            me: anis,
            own: &own,
            records: &none,
            admitted: &admitted,
        };
        assert_eq!(view.spouse(), Some(bao));
        // Bao names Cyr: contradictory claims, no couple (case 11).
        let records = BTreeMap::from([(bao, received(record(Some(cyr), &[], &[])))]);
        let view = View {
            records: &records,
            ..view
        };
        assert_eq!(view.spouse(), None);
        assert_eq!(view.roles()[&bao], FamilyRole::Member);
        // Bao names Anis: a couple.
        let records = BTreeMap::from([(bao, received(record(Some(anis), &[], &[])))]);
        let view = View {
            records: &records,
            ..view
        };
        assert_eq!(view.roles()[&bao], FamilyRole::Spouse);
        assert_eq!(view.roles()[&anis], FamilyRole::Me);
        assert_eq!(view.roles()[&cyr], FamilyRole::Member);
        // A spouse that left the family is no spouse.
        let alone = [anis, cyr];
        let view = View {
            admitted: &alone,
            ..view
        };
        assert_eq!(view.spouse(), None);
    }

    #[test]
    fn kit_needs_the_word_of_a_parent() {
        let (anis, bao, cyr) = (key(), key(), key());
        let admitted = [anis, bao, cyr];
        // Seen from Bao, spouse of Anis who welcomed Cyr.
        let own = record(Some(anis), &[], &[]);
        let records = BTreeMap::from([
            (anis, received(record(Some(bao), &[cyr], &[]))),
            (cyr, received(record(None, &[], &[anis, bao]))),
        ]);
        let view = View {
            me: bao,
            own: &own,
            records: &records,
            admitted: &admitted,
        };
        assert_eq!(view.roles()[&cyr], FamilyRole::Kit);
        // Seen from Cyr.
        let own = record(None, &[], &[anis, bao]);
        let records = BTreeMap::from([
            (anis, received(record(Some(bao), &[cyr], &[]))),
            (bao, received(record(Some(anis), &[], &[]))),
        ]);
        let view = View {
            me: cyr,
            own: &own,
            records: &records,
            admitted: &admitted,
        };
        // One parent attesting is enough for both.
        assert_eq!(view.roles()[&anis], FamilyRole::Parent);
        assert_eq!(view.roles()[&bao], FamilyRole::Parent);
        assert_eq!(view.status(false), Status::Nest);
        // A claim alone (no parent attests): of the family.
        let records = BTreeMap::from([(anis, received(record(Some(bao), &[], &[])))]);
        let view = View {
            records: &records,
            ..view
        };
        assert_eq!(view.roles()[&anis], FamilyRole::Member);
    }

    #[test]
    fn family_name_last_writer_wins() {
        let (anis, bao) = (key(), key());
        let admitted = [anis, bao];
        let own = named(record(Some(bao), &[], &[]), "des Carottes", 10);
        let records = BTreeMap::from([(
            bao,
            received(named(record(Some(anis), &[], &[]), "du Trèfle", 10)),
        )]);
        let view = View {
            me: anis,
            own: &own,
            records: &records,
            admitted: &admitted,
        };
        // At the same time, the greater text (case 7): the same on both.
        assert_eq!(
            view.family_name().map(|name| name.text),
            Some("du Trèfle".into())
        );
        let records = BTreeMap::from([(
            bao,
            received(named(record(Some(anis), &[], &[]), "du Trèfle", 9)),
        )]);
        let view = View {
            records: &records,
            ..view
        };
        assert_eq!(
            view.family_name().map(|name| name.text),
            Some("des Carottes".into())
        );
        // A member that is no spouse does not name the family.
        let records = BTreeMap::from([(
            bao,
            received(named(record(None, &[], &[]), "des Radis", 99)),
        )]);
        let view = View {
            records: &records,
            ..view
        };
        assert_eq!(
            view.family_name().map(|name| name.text),
            Some("des Carottes".into())
        );
    }

    #[test]
    fn statuses() {
        let (anis, bao) = (key(), key());
        let none = BTreeMap::new();
        let own = Record::default();
        let alone = [anis];
        let view = View {
            me: anis,
            own: &own,
            records: &none,
            admitted: &alone,
        };
        assert_eq!(view.status(false), Status::Free);
        assert_eq!(view.status(true), Status::Mastodon);
        let had_parents = record(None, &[], &[bao]);
        let view = View {
            own: &had_parents,
            ..view
        };
        assert_eq!(view.status(false), Status::Grown);
        let two = [anis, bao];
        let view = View {
            own: &own,
            admitted: &two,
            ..view
        };
        assert_eq!(view.status(false), Status::Simple);
        let married = record(Some(bao), &[], &[]);
        let view = View {
            own: &married,
            ..view
        };
        assert_eq!(view.status(false), Status::Founder);
    }

    #[test]
    fn lineage_rows() {
        let (anis, pompon, grain) = (key(), key(), key());
        let admitted = [anis, grain];
        let mut own = record(None, &[grain], &[]);
        own.lineage = Some(Lineage {
            born: Some(Birth {
                parents: vec!["Biscotte".into(), "Flocon".into()],
                family: "des Carottes".into(),
                grandparents: vec!["Noisette".into()],
            }),
            ..Lineage::default()
        });
        own.own = Some(Own {
            children: vec![
                OwnChild {
                    key: pompon.to_hex(),
                    name: "Pompon".into(),
                    at: 1,
                },
                OwnChild {
                    key: grain.to_hex(),
                    name: "Grain".into(),
                    at: 2,
                },
            ],
            ..Own::default()
        });
        let theirs = Record {
            lineage: Some(Lineage {
                spouse: "Caramel".into(),
                family: "du Trèfle".into(),
                children: vec![Child {
                    name: "Plume".into(),
                    at: 3,
                }],
                ..Lineage::default()
            }),
            ..Record::default()
        };
        let records = BTreeMap::from([(pompon, received(theirs))]);
        let mut members = Members::new();
        members.set(
            grain,
            Entry {
                name: "Grain".into(),
                present: true,
                at: 1,
            },
        );
        let view = View {
            me: anis,
            own: &own,
            records: &records,
            admitted: &admitted,
        };
        let rows = view.lineage(&members);
        let relations: Vec<(Relation, &str)> = rows
            .iter()
            .map(|row| (row.relation, row.name.as_str()))
            .collect();
        assert_eq!(
            relations,
            [
                (Relation::Grandparent, "Noisette"),
                (Relation::Parent, "Biscotte"),
                (Relation::Parent, "Flocon"),
                (Relation::Child, "Grain"),
                (Relation::Grandchild, "Plume"),
                (Relation::Child, "Pompon"),
            ]
        );
        let pompon_row = &rows[5];
        assert!(pompon_row.left_burrow);
        assert_eq!(pompon_row.partner, "Caramel");
        assert_eq!(pompon_row.family_name, "du Trèfle");
        assert!(!rows[3].left_burrow);
        assert_eq!(rows[4].via, "Pompon");
    }

    fn proposer(intent: Intent, status: Status) -> Proposer {
        Proposer {
            intent,
            status,
            couple: status == Status::Founder,
            full: false,
            crushes_full: false,
        }
    }

    fn asker(status: Option<Status>) -> Asker {
        Asker {
            status,
            crushes_full: false,
            kin: false,
            crush: false,
        }
    }

    /// The table of the decisions, cell by cell.
    #[test]
    fn decision_table() {
        use Decision::*;
        let free = proposer(Intent::Marry, Status::Free);
        let couple = proposer(Intent::Kit, Status::Founder);
        let crush = proposer(Intent::Crush, Status::Free);
        let rows: [(Option<Status>, Decision, Decision, Decision); 7] = [
            (None, Spouse, Kit, No(Why::Old)),
            (Some(Status::Free), Spouse, Kit, Crush),
            (Some(Status::Grown), Spouse, No(Why::Adoption), Crush),
            (Some(Status::Nest), Spouse, No(Why::Adoption), Crush),
            (
                Some(Status::Founder),
                No(Why::Married),
                No(Why::Married),
                Crush,
            ),
            (
                Some(Status::Mastodon),
                No(Why::Married),
                No(Why::Married),
                Crush,
            ),
            (Some(Status::Simple), No(Why::Busy), No(Why::Busy), Crush),
        ];
        for (status, marry, kit, crush_answer) in rows {
            assert_eq!(decide(&free, &asker(status)), marry, "marry {status:?}");
            assert_eq!(decide(&couple, &asker(status)), kit, "kit {status:?}");
            assert_eq!(
                decide(&crush, &asker(status)),
                crush_answer,
                "crush {status:?}"
            );
        }
        // Of the family already: kin, whatever the intent.
        for intent in [&free, &couple, &crush] {
            let kin = Asker {
                kin: true,
                ..asker(Some(Status::Free))
            };
            assert_eq!(decide(intent, &kin), No(Why::Kin));
        }
        // Three crushes on either side.
        let full_crushes = Proposer {
            crushes_full: true,
            ..crush
        };
        assert_eq!(
            decide(&full_crushes, &asker(Some(Status::Free))),
            No(Why::Crushes)
        );
        let asker_full = Asker {
            crushes_full: true,
            ..asker(Some(Status::Free))
        };
        assert_eq!(decide(&crush, &asker_full), No(Why::Crushes));
        // The same crush again: the same answer.
        let again = Asker {
            crush: true,
            ..asker_full
        };
        assert_eq!(decide(&full_crushes, &again), Crush);
        // A full family.
        let full = Proposer {
            full: true,
            ..couple
        };
        assert_eq!(decide(&full, &asker(Some(Status::Free))), Full);
        let single_full = Proposer {
            full: true,
            couple: false,
            status: Status::Founder,
            ..free
        };
        assert_eq!(decide(&single_full, &asker(Some(Status::Free))), Full);
        // A kit in the burrow marries: a new family, never full.
        let nest_full = Proposer {
            full: true,
            ..proposer(Intent::Marry, Status::Nest)
        };
        assert_eq!(decide(&nest_full, &asker(Some(Status::Free))), Spouse);
        // A single parent may marry (a family put together again).
        let single = Proposer {
            couple: false,
            ..proposer(Intent::Marry, Status::Founder)
        };
        assert_eq!(decide(&single, &asker(Some(Status::Free))), Spouse);
        // A couple does not marry again; a rabbit married on Mastodon
        // neither.
        assert_eq!(
            decide(
                &proposer(Intent::Marry, Status::Founder),
                &asker(Some(Status::Free))
            ),
            No(Why::Married)
        );
        assert_eq!(
            decide(
                &proposer(Intent::Marry, Status::Mastodon),
                &asker(Some(Status::Free))
            ),
            No(Why::Married)
        );
        // No kit without a couple or a single parent.
        assert_eq!(
            decide(
                &proposer(Intent::Kit, Status::Free),
                &asker(Some(Status::Free))
            ),
            No(Why::Busy)
        );
        // A simple family takes a free rabbit, as in 1.16.
        let simple = proposer(Intent::Marry, Status::Simple);
        assert_eq!(decide(&simple, &asker(None)), Simple);
        assert_eq!(decide(&simple, &asker(Some(Status::Grown))), Simple);
        assert_eq!(decide(&simple, &asker(Some(Status::Nest))), No(Why::Busy));
        // An unknown status (a later version): busy.
        assert_eq!(decide(&free, &asker(Some(Status::Unknown))), No(Why::Busy));
    }

    #[test]
    fn names_drawn() {
        assert_eq!(draw_name(&[0], true), "des Carottes");
        assert_eq!(draw_name(&[25], false), "of the Clover");
        assert_eq!(draw_name(&[], true), "des Carottes");
    }
}
