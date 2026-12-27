# 0067 — Many texts by the larger model, and how good it is in Bulgarian

Status: built and measured (`docs/measurements.md`, "Texts in Bulgarian"); to be read by a language teacher

## Problem

„Обработи текстове с ИИ“ (spec 0043) uses the model that fits in a browser. Measured in Bulgarian on 27 December, it
invents facts in summaries and corrects no mistake. The larger model, which computers with the app already run for
code and chats (specs 0025, 0027), is reached only by programmers. And there are no tasks for what a teacher does
most: say it more simply, make questions for a test.

## What

- **A `chat` job may carry many texts:** `{"model", "prompts", "system"?, "max_new_tokens"}`, the same shape as a
  browser model's job, to `POST /api/networks/{id}/jobs`. Each text becomes one chat request, answered by one computer
  that holds the model. Installed agents answer it as they are. Private networks only: a text goes to the network's
  own computers. A single request still goes through `/v1/chat/completions`.
- **The page chooses the model:** the larger one where a connected computer holds it, else the one in the browser. It
  says which and lets the person change it.
- **Two more ready tasks:** „Кажи го по-просто“ and „Въпроси за тест“. With the summary they are offered only with
  the larger model: the small one copies the text instead.
- **What is missing is said when nothing is connected too:** which kind of computer the job needs, not only that one is.
- **A fixed Bulgarian set** (`scripts/text-quality/`): own texts, so anyone may use them, with what a right answer must
  have. Both models are measured on it, what can be counted is counted by a script and the rest is read; the
  answers are kept beside the set. The page says of each model what was measured, and a task a model cannot do is not
  offered with it.

## Not in this spec

Comparing two computers' answers: language models on different cards write different right answers, so one computer
answers, as with chats. The network is the school's own.

## Acceptance criteria

1. A job of three texts is answered text by text; answers come back in the order of the texts; the public network,
   unknown models, empty and too long texts are refused, and the switch for AI jobs holds.
2. The page uses the larger model when a computer has it and the smaller when none has.
3. Both models' answers to the whole set are in the repository with the numbers.

## How it is verified

Coordinator tests with a simulated writer (1), Playwright (2), the measurement on real computers (3).
