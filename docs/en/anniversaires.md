**English** · [Français](../anniversaires.md)

# Birthdays

The Birthdays service, not in pynab, makes the rabbit sing on each person's birthday: it says
a wish, then sings "Joyeux anniversaire" (Happy birthday) with its lights.

[Back to contents](README.md)

## Adding a birthday

In the web interface, **Services** page, **House** category, **Birthdays** row:

1. "Name": the first name to celebrate (60 characters at most);
2. "Date of birth": the date; tick "Unknown year (no age shown)" if you only know the day
   and the month;
3. **Add**.

The row lists the birthdays, with the age reached and how long until then ("today",
"tomorrow", "in 12 days"). **Edit** and **Delete** are next to each one; before deleting, a
window asks "Delete this birthday?".

Someone born on 29 February is celebrated on 28 February in non-leap years.

## Wedding anniversaries (1.17)

A married rabbit, in the [Warren](garenne.md) or on [Mastodon](protocole-mastodon.md), also
celebrates its wedding every year, on the day of its marriage, at the same singing times: the
wedding music, and the wish "Alfalfa anniversary! Pompon and Caramel have been married for 2
years." if it is enrolled on a message server. A rabbit without a name is "a rabbit" there; on
Mastodon, the spouse is named by its account, without the instance ("ami" for
`ami@mastodon.example`). A rabbit has one spouse only, so one wedding: the Warren first.

The row shows the wedding with the birthdays ("Wedding with Caramel", the date, the name of the
anniversary, how long until it, the wish), without **Edit** nor **Delete**, with a note that says
where it changes: "Date to change in the Warren row." (**Change the name or the date**), or
"Wedding made on Mastodon.". No anniversary on the wedding day itself; a wedding on 29 February
is celebrated on the 28th in non-leap years. A wedding on Mastodon has anniversaries only if it
was made since 1.17 (pynab did not keep its date).

The day of the anniversary is read in the time zone of each rabbit: two spouses far from each
other (Paris and Montreal) may celebrate it a day apart, for a wedding made late in the evening.

The anniversaries have a name for years 1 (clover), 2 (alfalfa), 3 (carrot), 4 (dandelion),
5 (radish), 6 (lettuce), 7 (wild strawberry), 8 (hazelnut), 9 (cabbage), 10 (moon), 12 (poppy),
15 (dew), 20 (old oak), 25 (silver carrot), 30 (flowering meadow), 40 (moonlight) and 50 (golden
carrot); the other years, the number of years ("11 years of marriage"), and the wish starts with
"Happy wedding anniversary!".

## Singing times

"Singing times": the times at which the rabbit sings on the day, separated by commas, eight
per day at most. You can write `9:00`, `9h` or `9h30`. Three ready-made choices:

- Once (9 am);
- Three times (9 am, 1 pm, 7 pm);
- Morning and evening (8 am, 7:30 pm).

The row shows the next song: "Next song: ... (names)".
**Sing now!** makes the rabbit sing right away, to try it.

If the rabbit is asleep at the planned time, it sings when it wakes up, until the end of the
day.

After a start, the rabbit waits to be on time (it takes the time from the Internet) before
singing: until then, its clock may show any time. So it never sings at a wrong time, and each
planned song is sung once only. If the planned time passed less than an hour before its clock
is set, it sings at once.

## The wish

Before the song, the rabbit says a wish, by default "Joyeux anniversaire {prénom} !" (Happy
birthday {prénom}!), where `{prénom}` is replaced by the first name. For a custom wish,
**Edit** the birthday, choose "Custom" and write the text (200 characters at most), then
**Save the birthday**.

The wish is said by the [message server](messages.md), with a neutral synthetic voice:

- the rabbit must be enrolled on a server, in the Messages row; otherwise, the Birthdays row
  reminds you and the rabbit sings without a wish;
- the wish is prepared in advance, with the other voices of the rabbit: the row shows "Wish
  ready", "voice in preparation…" or "no message server". The rabbit asks the server for one
  voice at a time, at most 10 an hour and 30 a day (half of what the server grants it: the
  other half is left for the texts said at once); if the server is unavailable or refuses, it
  tries again later (10 minutes, then more if the server says "too many requests"); a text the
  server could not say is asked again the next day. The server prepares a voice in a few tens
  of seconds;
- a new text gives a new voice; the old one is deleted. The sound of the wish is kept on the
  rabbit, without being saved by `nabzctl backup`: after a restoration, the rabbit makes it
  again.

The service's code is in `nabz-rs/src/birthdays/`, the row's in
`nabz-rs/nabweb-rs/src/pages/birthdays.rs`.
