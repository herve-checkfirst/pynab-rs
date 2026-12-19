//! "Sleep while everyone is away": the rabbit sleeps through the override of
//! the Clock (as "go to sleep" by voice), and wakes at the first return.
//! Pure: what to write in the override, from what the Clock says; the state
//! ([`Sleep`]) is kept in the database (nabpresenced_config.welcome_sleep),
//! so that a restart of nabz neither forgets nor repeats what the welcome
//! did. It tells only what the welcome did with the override, never who.
//!
//! - When everyone leaves (and nobody keeps the rabbit awake or asleep by
//!   hand: no override of someone else), the rabbit sleeps. A "go to sleep"
//!   of someone (voice, tag, nabzctl, Home Assistant) already in force stays
//!   theirs: the welcome never takes it over, never lifts it, and does not
//!   greet while the rabbit sleeps on that order (`greeting_allowed`).
//!   While everyone is away, an override emptied by the Clock (its schedule
//!   agreed at bedtime) is set again once the schedule wants the rabbit
//!   awake; never over the override of someone else. (In the morning, the
//!   Clock may wake the rabbit, with its sound, before the next question
//!   puts it back to sleep: up to a minute.)
//! - At the first return, if the override is still the sleep of the welcome,
//!   it is emptied: the Clock's schedule decides. Only a rabbit without
//!   schedule is woken explicitly (`Some(false)`, remembered as the
//!   welcome's: the next departure sends it to sleep again). During quiet
//!   hours (or before the clock is synchronized), the wake-up is owed until
//!   they end.
//! - A wake-up or a sleep by hand (another override), the option or the card
//!   turned off (the override of the welcome is then emptied): the welcome
//!   lets go. Limit: a "go to sleep" said while the welcome already keeps
//!   the rabbit asleep writes the same `Some(true)`; nabz cannot tell it
//!   from its own, and lifts it at the first return.

/// What the welcome did with the override of the Clock.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Sleep {
    /// Nothing: the override, if any, is someone else's.
    #[default]
    Idle,
    /// Everyone is away: the rabbit sleeps (`Some(true)`, or the Clock's
    /// night).
    Asleep,
    /// Someone is back during quiet hours: the rabbit wakes when they end.
    WakeOwed,
    /// Woken by the welcome (`Some(false)`), the Clock having no schedule.
    Awoken,
}

impl Sleep {
    pub const ALL: [Sleep; 4] = [Sleep::Idle, Sleep::Asleep, Sleep::WakeOwed, Sleep::Awoken];

    /// Its key in the column `welcome_sleep`.
    pub fn key(self) -> &'static str {
        match self {
            Sleep::Idle => "idle",
            Sleep::Asleep => "asleep",
            Sleep::WakeOwed => "wake-owed",
            Sleep::Awoken => "awoken",
        }
    }

    pub fn from_key(key: &str) -> Option<Sleep> {
        Sleep::ALL.into_iter().find(|sleep| sleep.key() == key)
    }
}

/// Who is at home, as far as nabz knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// Somebody is at home.
    Someone,
    /// Everyone is away.
    Away,
    /// Not known yet (the start, a phone just added).
    Unknown,
}

/// What the Clock says now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockNow {
    /// The override (Some(true): sleep, Some(false): awake).
    pub override_: Option<bool>,
    /// What its schedule says (None: no schedule).
    pub scheduled: Option<bool>,
}

/// The override to write at a return: let the schedule decide, or, without
/// schedule, wake up.
pub fn override_on_return(scheduled: Option<bool>) -> Option<bool> {
    match scheduled {
        Some(_) => None,
        None => Some(false),
    }
}

/// May a return be greeted? Not while the rabbit sleeps on the order of
/// someone (an override `Some(true)` the welcome did not write): nabd would
/// only play the greeting if the rabbit woke within its expiration.
pub fn greeting_allowed(sleep: Sleep, clock: ClockNow) -> bool {
    clock.override_ != Some(true) || matches!(sleep, Sleep::Asleep | Sleep::WakeOwed)
}

/// The next state, and the override to write (None: nothing to write),
/// given the option (on, the card on with phones), who was and is at home,
/// the Clock, and quiet hours (or a clock not yet synchronized).
pub fn decide(
    sleep: Sleep,
    enabled: bool,
    (before, home): (Home, Home),
    clock: ClockNow,
    quiet: bool,
) -> (Sleep, Option<Option<bool>>) {
    if !enabled {
        // The welcome lets go, and takes back what it wrote.
        let ours = match sleep {
            Sleep::Asleep | Sleep::WakeOwed => clock.override_ == Some(true),
            Sleep::Awoken => clock.override_ == Some(false),
            Sleep::Idle => false,
        };
        return (Sleep::Idle, ours.then_some(None));
    }
    // An override changed by someone else: the welcome lets go.
    let sleep = match (sleep, clock.override_) {
        (Sleep::Asleep, Some(false)) | (Sleep::WakeOwed, Some(false) | None) => Sleep::Idle,
        (Sleep::Awoken, other) if other != Some(false) => Sleep::Idle,
        (sleep, _) => sleep,
    };
    let departure = home == Home::Away && before != Home::Away;
    match (sleep, home) {
        // Kept awake or asleep by someone (an override not written by the
        // welcome): left alone, never taken over.
        (Sleep::Idle, Home::Away) if departure && clock.override_.is_some() => (Sleep::Idle, None),
        (Sleep::Idle | Sleep::Awoken, Home::Away) if departure => {
            let value = if clock.scheduled == Some(true) {
                // Night for the Clock: its schedule keeps the rabbit asleep;
                // only the awake of the welcome goes.
                (clock.override_ == Some(false)).then_some(None)
            } else {
                (clock.override_ != Some(true)).then_some(Some(true))
            };
            (Sleep::Asleep, value)
        }
        (Sleep::Asleep | Sleep::WakeOwed, Home::Away) => {
            let wanted = clock.override_.is_none() && clock.scheduled != Some(true);
            (Sleep::Asleep, wanted.then_some(Some(true)))
        }
        (Sleep::Asleep | Sleep::WakeOwed, Home::Someone) => {
            if clock.override_ != Some(true) {
                // The Clock's night already took over.
                (Sleep::Idle, None)
            } else if quiet {
                (Sleep::WakeOwed, None)
            } else {
                match override_on_return(clock.scheduled) {
                    None => (Sleep::Idle, Some(None)),
                    Some(value) => (Sleep::Awoken, Some(Some(value))),
                }
            }
        }
        (sleep, _) => (sleep, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAVING: (Home, Home) = (Home::Someone, Home::Away);
    const AWAY: (Home, Home) = (Home::Away, Home::Away);
    const RETURN: (Home, Home) = (Home::Away, Home::Someone);
    const HOME: (Home, Home) = (Home::Someone, Home::Someone);

    fn clock(override_: Option<bool>, scheduled: Option<bool>) -> ClockNow {
        ClockNow {
            override_,
            scheduled,
        }
    }

    #[test]
    fn keys_both_ways() {
        for sleep in Sleep::ALL {
            assert_eq!(Sleep::from_key(sleep.key()), Some(sleep));
        }
        assert_eq!(Sleep::from_key(""), None);
    }

    #[test]
    fn sleeps_when_the_last_one_leaves() {
        assert_eq!(
            decide(Sleep::Idle, true, LEAVING, clock(None, Some(false)), false),
            (Sleep::Asleep, Some(Some(true)))
        );
        // Already asleep by the override: nothing more to write.
        assert_eq!(
            decide(
                Sleep::Asleep,
                true,
                AWAY,
                clock(Some(true), Some(false)),
                false
            ),
            (Sleep::Asleep, None)
        );
        // Option off: nothing.
        assert_eq!(
            decide(Sleep::Idle, false, LEAVING, clock(None, None), false),
            (Sleep::Idle, None)
        );
        // Unknown at the start: nothing decided.
        assert_eq!(
            decide(
                Sleep::Asleep,
                true,
                (Home::Unknown, Home::Unknown),
                clock(Some(true), None),
                false
            ),
            (Sleep::Asleep, None)
        );
    }

    /// Bedtime: the schedule agrees and empties the override; nothing is
    /// written at night; in the morning, everyone still away, sleep again.
    #[test]
    fn reaffirmed_while_everyone_is_away() {
        assert_eq!(
            decide(Sleep::Asleep, true, AWAY, clock(None, Some(true)), true),
            (Sleep::Asleep, None)
        );
        assert_eq!(
            decide(Sleep::Asleep, true, AWAY, clock(None, Some(false)), false),
            (Sleep::Asleep, Some(Some(true)))
        );
    }

    /// Someone woke the rabbit by hand (button, voice): respected, and a
    /// departure does not override it.
    #[test]
    fn a_wake_up_by_hand_ends_it() {
        assert_eq!(
            decide(
                Sleep::Asleep,
                true,
                AWAY,
                clock(Some(false), Some(false)),
                false
            ),
            (Sleep::Idle, None)
        );
        assert_eq!(
            decide(Sleep::Idle, true, LEAVING, clock(Some(false), None), false),
            (Sleep::Idle, None)
        );
    }

    /// Quiet hours 00:00–06:00, Clock asleep from 23:00 to 07:00, back at
    /// 23:30: the override is emptied, the Clock keeps the rabbit asleep
    /// (never Some(false), which would keep it awake all night).
    #[test]
    fn wake_up_follows_clock_schedule() {
        assert_eq!(
            decide(
                Sleep::Asleep,
                true,
                RETURN,
                clock(Some(true), Some(true)),
                false
            ),
            (Sleep::Idle, Some(None))
        );
        assert_eq!(override_on_return(Some(false)), None);
    }

    #[test]
    fn wake_up_without_clock_schedule() {
        assert_eq!(
            decide(Sleep::Asleep, true, RETURN, clock(Some(true), None), false),
            (Sleep::Awoken, Some(Some(false)))
        );
    }

    /// Without schedule: leave, come back, leave again: asleep again (the
    /// Some(false) of the welcome is not a wake-up by hand).
    #[test]
    fn without_schedule_sleeps_again_at_the_next_departure() {
        let (sleep, write) = decide(Sleep::Idle, true, LEAVING, clock(None, None), false);
        assert_eq!((sleep, write), (Sleep::Asleep, Some(Some(true))));
        let (sleep, write) = decide(sleep, true, RETURN, clock(Some(true), None), false);
        assert_eq!((sleep, write), (Sleep::Awoken, Some(Some(false))));
        let (sleep, write) = decide(sleep, true, HOME, clock(Some(false), None), false);
        assert_eq!((sleep, write), (Sleep::Awoken, None));
        let (sleep, write) = decide(sleep, true, LEAVING, clock(Some(false), None), false);
        assert_eq!((sleep, write), (Sleep::Asleep, Some(Some(true))));
    }

    /// Back during quiet hours (or before the clock is synchronized): asleep
    /// until they end, then awake.
    #[test]
    fn wake_up_owed_until_quiet_hours_end() {
        let (sleep, write) = decide(Sleep::Asleep, true, RETURN, clock(Some(true), None), true);
        assert_eq!((sleep, write), (Sleep::WakeOwed, None));
        let (sleep, write) = decide(sleep, true, HOME, clock(Some(true), None), true);
        assert_eq!((sleep, write), (Sleep::WakeOwed, None));
        assert_eq!(
            decide(sleep, true, HOME, clock(Some(true), None), false),
            (Sleep::Awoken, Some(Some(false)))
        );
        // Gone again meanwhile: asleep, nothing owed.
        assert_eq!(
            decide(
                Sleep::WakeOwed,
                true,
                LEAVING,
                clock(Some(true), None),
                true
            ),
            (Sleep::Asleep, None)
        );
        // Woken by hand meanwhile: nothing owed any more.
        assert_eq!(
            decide(Sleep::WakeOwed, true, HOME, clock(Some(false), None), false),
            (Sleep::Idle, None)
        );
    }

    /// "Go to sleep" by voice, then everyone leaves, then a return: the
    /// order stays, the rabbit sleeps on, no greeting; turning the option
    /// off does not lift it either.
    #[test]
    fn a_sleep_ordered_by_someone_stays_theirs() {
        let voice = clock(Some(true), Some(false));
        let (sleep, write) = decide(Sleep::Idle, true, LEAVING, voice, false);
        assert_eq!((sleep, write), (Sleep::Idle, None));
        assert_eq!(decide(sleep, true, AWAY, voice, false), (Sleep::Idle, None));
        assert_eq!(
            decide(sleep, true, RETURN, voice, false),
            (Sleep::Idle, None)
        );
        assert!(!greeting_allowed(sleep, voice));
        assert_eq!(
            decide(sleep, false, HOME, voice, false),
            (Sleep::Idle, None)
        );
        // The sleep of the welcome: it greets once it has woken the rabbit.
        assert!(greeting_allowed(Sleep::Asleep, voice));
        assert!(greeting_allowed(Sleep::Idle, clock(None, Some(false))));
        // A sleep ordered while the welcome kept the rabbit awake (no schedule).
        assert_eq!(
            decide(Sleep::Awoken, true, LEAVING, voice, false),
            (Sleep::Idle, None)
        );
    }

    /// The override changed by someone else meanwhile (no longer a sleep):
    /// left alone at the return.
    #[test]
    fn return_leaves_an_override_of_someone_else() {
        assert_eq!(
            decide(Sleep::Asleep, true, RETURN, clock(None, Some(false)), false),
            (Sleep::Idle, None)
        );
        assert_eq!(
            decide(Sleep::Awoken, true, LEAVING, clock(Some(true), None), false),
            (Sleep::Idle, None)
        );
    }

    /// Turned off while asleep or awoken: the override of the welcome goes,
    /// never one of someone else.
    #[test]
    fn disable_takes_back_the_override() {
        assert_eq!(
            decide(Sleep::Asleep, false, AWAY, clock(Some(true), None), false),
            (Sleep::Idle, Some(None))
        );
        assert_eq!(
            decide(Sleep::Awoken, false, HOME, clock(Some(false), None), false),
            (Sleep::Idle, Some(None))
        );
        assert_eq!(
            decide(Sleep::Asleep, false, AWAY, clock(Some(false), None), false),
            (Sleep::Idle, None)
        );
        assert_eq!(
            decide(Sleep::Idle, false, AWAY, clock(Some(true), None), false),
            (Sleep::Idle, None)
        );
    }
}
