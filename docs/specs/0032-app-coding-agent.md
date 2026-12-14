# 0032 — A coding agent in the app

Status: built (14 December 2026); the run on the real model waits for King or the ThinkPad

## Problem

Рояк already serves a language model from the network's own computers to agent harnesses
(spec 0027): Hermes Agent wrote a module and its tests through it. But that needs a
terminal, an API key and a harness installed by hand. A school or a team should get the
same from the app they already have: describe what to build, watch it being built in a
folder on this computer, keep or undo what it did.

## What

**„Агент“**, a screen of the app for a signed-in admin or owner of a private network:

- **A project**: a folder on this computer the agent works in, chosen with the system's
  folder picker. Nothing outside it is read or written.
- **A conversation** with the model the network's devices hold (`/v1/models`), through
  `/v1/chat/completions` with the app's session (spec 0031). Conversations are kept on
  this computer, per project, and can be reopened, renamed and deleted.
- **Tools** the model calls, run by the app on this computer:
  - `list_files` (a folder's tree, without `.git`, `node_modules`, `target` and the like),
  - `read_file` (with line numbers, a range of lines for long files),
  - `write_file` (a new file or the whole of one),
  - `edit_file` (replace one exact passage with another; refused when the passage is
    missing or not unique),
  - `search` (a text across the project's files),
  - `run_command` (a shell command in the project's folder, with a time limit; its output,
    shortened when long).
- **Control**: three modes. *Ask* (the model may read; every write and command waits for
  „Разреши“), *Edits* (writes go ahead, commands wait), *Auto* (everything goes ahead).
  A stop button ends the turn at once. Each write keeps the file as it was, so a change
  can be undone from its card; „Върни всичко“ undoes the whole conversation's changes.
- **What the person sees**: the conversation; each tool call as a card (the command and
  its output, a file's diff), which device answered each turn and how long it took; the
  files this conversation changed.

The loop: the app sends the conversation and the tools; the model answers with text or
tool calls; the app runs (or asks to run) the calls and sends the results back, until the
model answers without a call or the person stops it (at most 40 steps a turn).

## Safety

- Paths are resolved inside the project's folder; `..`, absolute paths and links leading
  out are refused.
- A command runs with the project as its working folder, the person's own rights, no
  input, a 120 s limit and 64 KB of output kept. In *Ask* and *Edits* mode nothing runs
  before the person allows it; the card shows the exact command.
- Prompts go only to a private network's devices (spec 0027): the public network is not
  offered.

## Not in this spec

Running commands in the WebAssembly sandbox of spec 0025 (layer 2 of spec 0027), several
agents on several computers at once (layer 3), streaming tokens as they are written (the
devices answer a turn whole today), git commits by the agent.

## Acceptance criteria

1. With a project folder and a network whose devices hold a model, a request („напиши
   функция за прости числа и тестове за нея и ги пусни“) ends with the files written and
   the tests run, every step visible.
2. In *Ask* mode no file changes and no command runs before „Разреши“; „Откажи“ tells the
   model it was refused.
3. A path outside the project is refused for every tool.
4. Undo restores a written or edited file, and removes a file the agent created.
5. Stop ends the turn; the conversation stays and can go on.

## How it is verified

Rust tests for the tools (paths, edits, undo, the command's limits); TypeScript tests for
the loop against a scripted model; a run in the app on this Mac against a network whose
devices hold the real model (King or the ThinkPad), with the stand-in of `sim-worker
--model` when they are off.
