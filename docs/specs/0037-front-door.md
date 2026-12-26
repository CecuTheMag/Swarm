# 0037 — The home page and the guide say what Рояк does today

Status: built (26 December 2026)

## Problem

The home page showed renders and π as the applications and neural networks as „скоро“,
months after they worked. It named neither the timetable nor speech to text, the two jobs
that save a school the most work. The guide sent a school to a terminal
(`swarm-agent install --join КОД`) although the desktop app exists.

## What

- **Home, „Приложения“:** five cards, the two most useful first and wider: the school's
  timetable, a recording into text, then texts with a language model, neural networks,
  genes and proteins. Renders, π, code and own programs are one line with a link to the
  guide. Nothing is announced as coming.
- **Home, „Училища“:** the app computes while nobody uses the PC; where nothing can be
  installed, an open page is enough.
- **Guide:** the lab section is the app, step by step: which file, what Windows and macOS
  ask about an unsigned program, where the code goes. The command line is folded away for
  system administrators. A section for teachers explains a recording into text, with its
  limits: a computer with a graphics card, a private network, about one word in nine wrong.
- **Claims are only what is measured or built** (spec 0036 for speech, 0030 for the app).

## Acceptance criteria

1. The first two applications on the home page are the timetable and speech; the word
   „скоро“ is not on the page.
2. The guide's lab section begins with downloading the app; no command is visible until
   the administrators' part is opened.
3. Links from the home page land on the guide's sections.
4. No sideways scrolling at 320 and 375 px.

Tests: `web/e2e/look.e2e.ts`.
