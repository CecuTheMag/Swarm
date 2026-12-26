# 0043 — The console starts from what a person wants

Status: implemented

## Problem

After signing in, a teacher sees twelve tabs and a form with eleven kinds of job, from π to
sequence search. What saves a school work (a timetable, a recording as text, many texts
through a language model) is in there, but nothing leads to it, nothing says how long it
will take, and a job that cannot start only says „чака“.

## What

1. **Simple and full view.** Simple is what everyone starts with: four sections, „Начало“,
   „Задачи“, „Компютри“, „Хора“, and a button „За напреднали“ which shows the rest. The
   choice is kept in the browser. Nothing is removed: every address works in both views, and
   a section opened by its address is shown among the tabs.
2. **„Начало“ asks what to do:** „Направи разписание“, „Превърни запис в текст“, „Обработи
   текстове с ИИ“, „Добави компютри“. Someone who may only watch sees the last jobs instead.
3. **Each choice is one short page**: a file or a try-it example, one line saying how long it
   will take and on how many computers, one button. Checking, sizes and the model are chosen
   by the system; the exact settings stay in the full form. After the button the page of the
   job itself opens, not the list.
4. **It says whether it can run, before and after.** `GET /api/networks/{id}/ready` answers
   for a kind of job: how many computers are connected that can take it, how many are needed,
   how long one part took lately, and what stands in the way. The page says it in words with
   the button that helps:

| In the way | Said | Button |
|---|---|---|
| nothing connected | Няма включен компютър | Добави компютри |
| none that can | Включените компютри не могат | Какъв компютър трябва |
| one, two needed | Нужен е още един компютър | Добави компютри |
| paused | Мрежата е на пауза | Пусни мрежата |
| outside hours | Мрежата работи от … | Часове на работа |

A time is given only when parts of the same kind (and model) were computed in this network
before: their median × copies ÷ computers. Otherwise the page says that the time will be
known once the first parts are ready; it never guesses.

## Acceptance

- A new owner sees four tabs and four choices; the full view shows all sections, and the
  choice survives a reload.
- From „Начало“ a timetable of the sample school is started with two clicks and its page
  opens; the same for sample texts. A recording is a file or is made on the spot.
- `ready` counts a person's devices once, leaves out banned and paused ones and those whose
  graphics card is too small, and gives no time without earlier parts; only members may ask.
- A job waiting for a second computer says so on its page, and stops saying it when one joins.
- 320 to 1280 px without sideways scrolling, keyboard only, both themes.
