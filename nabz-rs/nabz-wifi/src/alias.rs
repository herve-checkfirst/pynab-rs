//! The short name of the rabbit on the network, `nabaztag.local`, beside its
//! own (`nabaztag-<nnn>.local`, unique): with a single rabbit at home, the
//! address that is easy to remember. Published through Avahi (D-Bus), as
//! `avahi-publish -a -R` would: an address record for the IPv4 address of
//! the Wi-Fi device, without reverse record (the address keeps the own name
//! of the rabbit).
//!
//! Every [`PERIOD`], the address is read again: when it changes (DHCP, the
//! access point of the portal), the name moves with it. Another machine that
//! already has the name (a second rabbit) keeps it: Avahi reports a
//! collision, and the name is asked again only [`AFTER_COLLISION`] later. An
//! Avahi that stops or restarts drops the name: it is published again at the
//! next period. A rabbit whose own name is already `nabaztag` publishes
//! nothing.

use std::net::Ipv4Addr;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::time::{Instant, sleep};
use zbus::Connection;
use zbus::zvariant::OwnedObjectPath;

use crate::nm::{Nm, call_raw};

/// The short name, that the interface accepts too (SHORT_NAME of
/// nabweb-rs/src/app.rs, the same name).
pub const NAME: &str = "nabaztag.local";
/// The host name that already gives it.
const HOST: &str = "nabaztag";
/// How often the address and the name are checked.
const PERIOD: Duration = Duration::from_secs(30);
/// How long after a collision the name is asked again.
const AFTER_COLLISION: Duration = Duration::from_secs(5 * 60);

const AVAHI: &str = "org.freedesktop.Avahi";
const SERVER: &str = "org.freedesktop.Avahi.Server";
const ENTRY_GROUP: &str = "org.freedesktop.Avahi.EntryGroup";
/// `AVAHI_IF_UNSPEC`: the interface that has the address.
const IF_UNSPEC: i32 = -1;
/// `AVAHI_PROTO_INET`.
const PROTO_INET: i32 = 0;
/// `AVAHI_PUBLISH_NO_REVERSE`.
const PUBLISH_NO_REVERSE: u32 = 16;
/// `AVAHI_ENTRY_GROUP_COLLISION` and `AVAHI_ENTRY_GROUP_FAILURE`.
const STATE_COLLISION: i32 = 3;
const STATE_FAILURE: i32 = 4;

/// The name as published: its entry group in Avahi, and the address.
struct Published {
    group: OwnedObjectPath,
    address: Ipv4Addr,
}

/// What Avahi says of the published name.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Group {
    /// Being probed, or established.
    Fine,
    /// Another machine has the name.
    Collision,
    /// No answer: Avahi stopped or restarted, the name is gone with it.
    Gone,
}

/// What to do at a period.
#[derive(Debug, PartialEq)]
struct Plan {
    /// Withdraw the published name.
    withdraw: bool,
    /// Because of a collision: wait [`AFTER_COLLISION`] before asking again.
    collided: bool,
    /// Publish the name for this address.
    publish: Option<Ipv4Addr>,
}

/// The plan, from the name published (its address and what Avahi says of
/// it), the address of the device, and whether a collision is still
/// waited out.
fn plan(published: Option<(Ipv4Addr, Group)>, address: Option<Ipv4Addr>, waiting: bool) -> Plan {
    let keep = matches!(published, Some((at, Group::Fine)) if Some(at) == address);
    if keep {
        return Plan {
            withdraw: false,
            collided: false,
            publish: None,
        };
    }
    let collided = matches!(published, Some((_, Group::Collision)));
    Plan {
        withdraw: published.is_some(),
        collided,
        publish: address.filter(|_| !collided && !waiting),
    }
}

/// Publishes [`NAME`] while nabz-wifi runs; never returns.
pub async fn run(nm: &Nm, hostname: &str) {
    if hostname == HOST {
        tracing::info!("{NAME}: already the name of the rabbit");
        return std::future::pending().await;
    }
    let bus = nm.bus();
    let mut published: Option<Published> = None;
    let mut waiting_until: Option<Instant> = None;
    // A failure is said once, until the name is published again.
    let mut said_failure = false;
    loop {
        let address = nm.ipv4().await.unwrap_or_else(|error| {
            tracing::debug!(%error, "IPv4 address not read");
            None
        });
        let seen = match &published {
            Some(current) => Some((current.address, state(bus, &current.group).await)),
            None => None,
        };
        let waiting = waiting_until.is_some_and(|until| Instant::now() < until);
        let plan = plan(seen, address, waiting);
        if plan.withdraw
            && let Some(current) = published.take()
        {
            free(bus, &current.group).await;
        }
        if plan.collided {
            tracing::info!(
                "{NAME} is taken by another machine of the network: asked again in {} minutes",
                AFTER_COLLISION.as_secs() / 60
            );
            waiting_until = Some(Instant::now() + AFTER_COLLISION);
        }
        if let Some(address) = plan.publish {
            match publish(bus, address).await {
                Ok(group) => {
                    tracing::info!(%address, "{NAME} published");
                    said_failure = false;
                    published = Some(Published { group, address });
                }
                Err(error) if !said_failure => {
                    tracing::warn!(error = format!("{error:#}"), "{NAME} not published");
                    said_failure = true;
                }
                Err(error) => tracing::debug!(error = format!("{error:#}"), "{NAME} not published"),
            }
        }
        sleep(PERIOD).await;
    }
}

/// A new entry group with the address record of [`NAME`], committed.
async fn publish(bus: &Connection, address: Ipv4Addr) -> Result<OwnedObjectPath> {
    let group: OwnedObjectPath = call_raw(bus, AVAHI, "/", SERVER, "EntryGroupNew", &())
        .await?
        .body()
        .deserialize()
        .context("reply of EntryGroupNew")?;
    let added = call_raw(
        bus,
        AVAHI,
        group.as_str(),
        ENTRY_GROUP,
        "AddAddress",
        &(
            IF_UNSPEC,
            PROTO_INET,
            PUBLISH_NO_REVERSE,
            NAME,
            address.to_string(),
        ),
    )
    .await;
    let committed = match added {
        Ok(_) => call_raw(bus, AVAHI, group.as_str(), ENTRY_GROUP, "Commit", &())
            .await
            .map(drop),
        Err(error) => Err(error),
    };
    if let Err(error) = committed {
        free(bus, &group).await;
        return Err(error);
    }
    Ok(group)
}

async fn state(bus: &Connection, group: &OwnedObjectPath) -> Group {
    let state = async {
        let reply = call_raw(bus, AVAHI, group.as_str(), ENTRY_GROUP, "GetState", &()).await?;
        reply
            .body()
            .deserialize::<i32>()
            .context("reply of GetState")
    };
    match state.await {
        Ok(STATE_COLLISION | STATE_FAILURE) => Group::Collision,
        Ok(_) => Group::Fine,
        Err(error) => {
            tracing::debug!(error = format!("{error:#}"), "{NAME}: no entry group");
            Group::Gone
        }
    }
}

/// Withdraws the name; an entry group already gone (with Avahi) is fine.
async fn free(bus: &Connection, group: &OwnedObjectPath) {
    if let Err(error) = call_raw(bus, AVAHI, group.as_str(), ENTRY_GROUP, "Free", &()).await {
        tracing::debug!(
            error = format!("{error:#}"),
            "{NAME}: entry group not freed"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 7);
    const OTHER: Ipv4Addr = Ipv4Addr::new(192, 0, 2, 8);

    fn expect(withdraw: bool, collided: bool, publish: Option<Ipv4Addr>) -> Plan {
        Plan {
            withdraw,
            collided,
            publish,
        }
    }

    #[test]
    fn published_once_then_kept() {
        assert_eq!(
            plan(None, Some(HOME), false),
            expect(false, false, Some(HOME))
        );
        assert_eq!(
            plan(Some((HOME, Group::Fine)), Some(HOME), false),
            expect(false, false, None)
        );
    }

    #[test]
    fn follows_the_address() {
        assert_eq!(
            plan(Some((HOME, Group::Fine)), Some(OTHER), false),
            expect(true, false, Some(OTHER))
        );
        // No address any more (Wi-Fi lost): withdrawn, nothing published.
        assert_eq!(
            plan(Some((HOME, Group::Fine)), None, false),
            expect(true, false, None)
        );
        assert_eq!(plan(None, None, false), expect(false, false, None));
    }

    /// Another machine keeps the name: withdrawn, and not asked again
    /// while the collision is waited out.
    #[test]
    fn collision_waits() {
        assert_eq!(
            plan(Some((HOME, Group::Collision)), Some(HOME), false),
            expect(true, true, None)
        );
        assert_eq!(plan(None, Some(HOME), true), expect(false, false, None));
        assert_eq!(
            plan(None, Some(HOME), false),
            expect(false, false, Some(HOME))
        );
    }

    /// Avahi restarted: the name is published again at once.
    #[test]
    fn avahi_gone() {
        assert_eq!(
            plan(Some((HOME, Group::Gone)), Some(HOME), false),
            expect(true, false, Some(HOME))
        );
    }
}
