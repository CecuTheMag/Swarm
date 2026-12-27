# 0061 — The school's own timetable beside ours

Status: built; not yet used by a school (criterion 6)

## Problem

Whether a timetable of ours is good means little by itself. A deputy director has one already,
made by hand or by another program, and asks one question: is this better than what we have?
So far nobody can answer, because the site scores only timetables it has found.

## What

On the page of a found timetable, „Сравни с досегашното разписание“ takes the timetable the
school works by now and shows the two side by side, rule by rule.

- **The file.** Excel or CSV, in either of two forms: a table with a column for each class and a
  row for each period, with the subject in each cell (and the teacher on the next line, when a
  class has the subject with two); or a list with a row for each hour (Ден, Час, Паралелка,
  Предмет, and Учител where needed). These are the forms our own Excel file has, so that file
  reads back too. A ready table with the school's classes and periods can be downloaded, with
  the plan on a second sheet to copy the subjects' names from.
- **It must be the same plan.** Every weekly hour of the plan is somewhere in the file, and
  nothing else. What does not fit is named, with its place, and nothing is compared until all
  of it fits: a timetable with hours missing would look better than it is.
- **The same rules.** Both are counted by the code the coordinator scores with (spec 0015), over
  the school as the job has it. Pins are left out of the comparison: they say where hours of
  our timetable must be, often after an edit, and the school's own never knew them.
- **It stays in the browser.** The file is not sent anywhere and not kept.
- The comparison downloads as Excel, dated, for whoever has to be shown it.

The page says that only the rules entered here are compared: a wish that nobody typed in is not
counted against either timetable.

## Acceptance criteria

1. Any timetable written by our own Excel export, in either form, reads back as the same
   timetable (property test).
2. A missing hour, an extra one, a subject that is not in the class's plan, an unknown class,
   day or period: each is named with its place, and nothing is compared.
3. A subject a class has with two teachers is told apart by the teacher, or refused.
4. The counts for the school's own timetable are the coordinator's, and pins count for neither.
5. In the browser, in every engine: the form is downloaded, a filled one is compared, a wrong
   one is explained, no request leaves the page.
6. A school compares its real timetable with ours and says whether it would use ours, and why.

## How it is verified

1 to 4: `compare.spec.ts`. 5: `e2e/timetables.e2e.ts`. 6 needs a school.

## Not in this spec

Reading other programs' files as they are: that waits for a real one.
