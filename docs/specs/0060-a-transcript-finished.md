# 0060 — A transcript a person can finish

Status: built (27 December 2026); not yet used by teachers (criterion 6)

## Problem

One word in nine of a Bulgarian transcript is wrong (spec 0036), and names are the worst: a
teacher must put them right one by one, in Word, with the recording open in another program and
no way to find the place. That can take longer than the transcript saved.

## What

- **Names and terms.** Whoever sends a recording may write up to 300 characters of names and
  terms that are said in it. Every device gives them to Whisper as what was said before, so it
  spells them that way. The list travels with the job, sealed like the rest of it (spec 0054).
- **Corrected in its place.** In the transcript, an administrator clicks a part, puts it right
  and saves; „Запази и напред“ goes on to the next part and plays it. What the computers heard
  stays, and one button brings it back.
- **The sound beside it.** The server deletes the sound when the job ends, and that stays so.
  The tab that sent the recording still has it; later the person opens the same file from their
  own computer. It is compared with the places where the recording was cut, and never sent.
- **Once, not ten times.** When a correction changes one name or term that is also elsewhere in
  the transcript, the page offers to change it everywhere.
- **Two people.** Each part has a version. Who saves over a colleague's newer text is told, sees
  both texts, and decides.
- **Everything uses the corrected text:** Word, subtitles, plain text, and „Обобщи с ИИ“, which
  carries it to the page for texts (spec 0043), where it is seen before anything starts.
- **How much it took.** The page counts the words corrected of all that were heard, so that a
  trial with teachers ends in a number. A part nobody touched may be right or not yet read.
- Corrections are deleted with their job. They say who made them by pointing at the account, so
  a deleted account leaves no name.

## Do names help? Measured before it was built

The 40 FLEURS recordings of spec 0036, with a list of names and terms said in them (21 places),
and with a list of names nobody says ([measurements](../measurements.md#names-and-terms-spec-0060)):
names right rise from 13 to 19 of 21 and words wrong fall from 11.1 % to 10.1 %. A list that
does not fit costs 0.5 points, so the form asks only for what is really said.

## Acceptance criteria

1. A list of names reaches the model; one that is too long or holds the model's own marks is
   refused.
2. A corrected part is there after a reload, in every download and in the summary's text; what
   was heard can be brought back.
3. A save is whole or not at all, and never over a newer text.
4. The text is sealed in the database, and only administrators of the network may change it.
5. Another recording is not accepted as the sound of this one, and nothing is uploaded.
6. Two teachers use it on their own lessons and say what still takes them time (spec for that
   follows their notes).

## How it is verified

1, 3 and 4: `templates/asr.rs`, `tests/networks.rs`, `tests/attacks.rs`. 2 and 5:
`e2e/speech.e2e.ts`, `transcript.spec.ts`. 6 needs people.

## Not in this spec

Moving where a part begins, who is speaking, a list of names kept for the whole network.
