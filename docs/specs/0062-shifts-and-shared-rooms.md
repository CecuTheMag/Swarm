# 0062 — Two shifts, several rooms of a kind, a class's longest day

Status: built and measured (docs/measurements.md, "Against published problems")

## Problem

The timetable search (spec 0013) knows a school that starts everyone at the first period. Many
Bulgarian schools cannot be described that way:

- **Two shifts.** The older classes come in the morning, the younger after noon. Today a class of the
  second shift is counted as starting late every single day, and the longest day allowed, 12 periods,
  is too short for two shifts of seven.
- **Several rooms of a kind.** Three computer rooms or two gyms: any will do. Today each lesson names
  one room, so the deputy director has to share the rooms out by hand before the search begins.
- **A class's longest day.** "No more than six periods for the fifth grade" can only be hoped for.

Measuring on published problems of real schools (criterion 8) showed two more, which cost nearly all of
the distance to the best known results:

- **Double lessons** („блок часове“): art, workshops or a test need two periods in a row.
- **A teacher's days.** Someone who teaches in two schools or lives far away should come in on few days.

## What

Five optional fields; a school without them is searched exactly as before.

1. **A class's shift**: `from` and `to`, the first and the last period it may have lessons, from 0
   in the data and from 1 wherever people see them. Outside is a hard violation, like an unavailable slot. A late start is counted from
   `from`, not from the first period of the day. The most periods in a day grows from 12 to 14.
2. **How many of a room there are**: `count`, 1 unless said. That many lessons at once are no clash;
   each one more is. The found timetable says which of them each lesson gets („Компютърен кабинет 2“),
   shared out in order, so the printed timetable needs no work by hand.
3. **A class's most periods in a day**: `max_per_day`. Each period beyond it is a hard violation: it is
   a rule for the children's sake, not a wish.
4. **A lesson's double lessons a week**: `doubles`, exactly so many. Each one missing or too many costs 20,
   and where a lesson says so, its hours of one day must be in a row (as its most in a day, 50 for each
   apart). Left out, it does not matter; 0 means none. A run of three is one double.
5. **A teacher's most days a week**: `max_days`. Each day beyond it costs 40. Both are wishes, not hard rules.

Moving one hour at a time, or trading two hours of a class, cannot improve a full week with such wishes: the
way to a better one leads through clashes. A school that uses any of the five is therefore also searched by
*chains* (Kempe chains): a class trades two slots, and so does every class whose teacher or only room would
otherwise be needed twice. The two hours of a double move together. A chain counts for the hours it moves, so
that a unit stays about as much work for a phone in a school of any size.

In the editor classes are ticked, one or many at a time, and given their first and last period and their
longest day together. A class's grid, on the screen and on paper, shows only its shift. An Excel plan has
four more sheets, each optional: „Седмица“ (days, periods), „Паралелки“ (from, to, longest day), „Учители“
(most a day, most days) and „Стаи“ (how many); the plan has a column „Блокове по 2 часа“.

**Devices with an older version** refuse a school with fields they do not know. A device says that its
solver knows these rules (`tt:shifts`), and such a job is given only to those; the job's page says so if
none is there. The template's hash is unchanged, so older devices go on with every other school; the
new rules' exact answers are pinned in a file of their own, `templates/tt/vectors-shifts.json`.

## Acceptance criteria

1. A school without the new fields gives the same timetables bit for bit (the vectors of specs 0013 and
   0015 unchanged); new vectors pin the new rules, and native and WebAssembly agree on them.
2. The cost kept move by move equals the cost from scratch with all five (property tests).
3. A school of two shifts with shared teachers and rooms is solved with no hard violation, and no class
   of the second shift is counted as late.
4. A shift that is empty or too short for the class's plan, a count of 0, and more hours than a class's
   longest days can hold are refused or named in the editor before a search, in words.
5. No room number is given twice at one time (property test).
6. An older device is never given such a job.
7. In every browser engine: the shift is set for several classes at once, survives Excel out and in, and
   the found timetable shows the room's number; a double lesson is found as one, on one day.
8. Quality is measured on a published set of school timetabling problems, as far as its rules are ours,
   with the best known results beside ours; what our rules cannot express is said.

## How it is verified

1 to 5: `cargo nextest run -p timetable` and the coordinator's tests; 4, 5: also Vitest; 6: a
coordinator test with an old device; 7: Playwright; 8: `docs/measurements.md`.
