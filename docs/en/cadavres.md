**English** · [Français](../cadavres.md)

# Exquisite corpses

The "Exquisite corpses" service, new in 1.25, has the rabbit make up funny sentences, as in the
game of the same name: it puts words drawn at random together ("The shy hedgehog tickles the moon
in the bathtub."), then says them, at moments drawn at random, while it is awake. It is **off by
default**.

[Back to contents](README.md)

## The Exquisite corpses row

**Services** page, **Games and surprises** category. The switch of the row turns it on or off.
In the row:

- **For example**: a sentence drawn when the row opens, with the settings of the moment;
  **Another one** draws a new one (it is not said);
- **How often**: **Once a day** (default), **Twice a day**, **Three times a day**, or **Never
  (only with "Say one now")**. It is a ceiling: the rabbit counts the sentences said in the day,
  and never says more. The moments are drawn at random, outside the hours of sleep of the Clock
  row. As for the Surprises, without hours of sleep set in the Clock, the rabbit may speak at any
  time, at night too;
- **Say one now**: the rabbit says a ready sentence at once, and the row writes it (The rabbit
  says: "…"). If it has none yet, the row says why and when it will (see below);
- **Kinds of sentences**: all five are checked by default; at least one is needed;
- **Family and pet names**: first names of the family, and the names of the pets of the house,
  which the sentences sometimes speak of ("According to Emma, it will rain socks in the
  playground."). Thirty at most, of 30 characters each: Latin letters, accented or not, with
  spaces, hyphens or apostrophes between them. **Remove** asks for a confirmation.

Before each sentence, the rabbit salutes with its ears, its lights on.

## The five kinds of sentences

| Kind | For example |
|---|---|
| Classics | The shy cat tickles the moon in the bathtub. |
| Twisted proverbs | Never wake a sleeping teapot. |
| Fake weather forecasts | Tomorrow, showers of socks on the roof. |
| Did you know? | Did you know? Penguins snore in the fridge. |
| Small ads | For sale: a polite teapot, very chatty. Reason for selling: a trampoline. |

Each kind has several turns of phrase. The sentences are in the language of the rabbit (French or
English), with the right agreements: in English, "a" and "an", the plurals and the verbs in -s;
in French, the articles, the elision (« l'éléphant », « d'Yves », but « le hérisson », « le
ouistiti »), « au », « aux », « du », « des », the feminine and plural of the adjectives.

## For children

The sentences are made to be heard by children of 6:

- a name, a person or an animal is never eaten, swallowed, sold, bought, caught, wrapped, peeled,
  tasted nor laughed at: these verbs take things only;
- the small ads sell, swap and look for things only;
- no word frightens or mocks anyone (neither the body, nor the hair, nor the weight);
- "very" and "a little" go only with adjectives that allow it (not "very tiny").

Tests draw tens of thousands of sentences, with names, and check each of these rules.

## The voice of the sentences

The rabbit says its sentences with the same voice as its messages: that of the message server, or
its own, which it computes itself (see [Messages](messages.md)). So it draws its sentences in
advance, enough for the coming day, plus one for **Say one now**, and prepares their voice:

- with a message server, in a few minutes: the sentences, names included, are sent to that server
  to be spoken;
- without a server, the rabbit computes the voice itself, **at night**: the first sentences are
  ready the next day, and nothing leaves the rabbit;
- without any voice (no server, the rabbit's own voice not ready), **How often** and **Say one
  now** are greyed out, and the row gives the state of the rabbit's voice, as the System page does.

A sentence whose voice is not ready is not said: the rabbit waits for the next moment, with no
catching up. Likewise, a moment missed by more than an hour (the rabbit off) is drawn again, and
nothing is said on waking. A sentence is said once; an hour later, it is removed, with its voice.
When the settings change (the language, a kind unchecked, a name removed, the row off), the
sentences drawn that no longer fit are set aside, and others are drawn; when they change, or the
hours of sleep do, the next moment is drawn again.

## On Telegram and through the Warren

`/cadavre` writes a new sentence at once, in the language of the rabbit, with the kinds and the
names of the row, even when the row is off or the rabbit sleeps. Nothing is said aloud. The
command works on [Telegram](telegram.md) and through the private messages of the
[Warren](garenne.md).

## The lists of words

The words are in the `nabcadavre` crate of nabz (`nabz-rs/nabcadavre/mots/fr` and `mots/en`), one
word a line, with what the agreements and the children need (gender, plural, elision, living or
not, place of the adjective and whether it goes after "very", forms of the verb, and whether it
takes things only). These lists are under the **CC0 1.0** licence (public domain): free for
everyone, with no condition.

## Database and backup

The settings and the sentences drawn in advance are in the tables `nabcadavred_config` (the row),
`nabcadavred_name` (the names of the family and the pets), `nabcadavred_phrase` (the sentences
drawn in advance) and `nabcadavred_voice` (their voices, to remove them), so in the
[backup](nabzctl.md); the files of the voices are not, the rabbit makes them again. Going back to
1.24 ignores these tables.
