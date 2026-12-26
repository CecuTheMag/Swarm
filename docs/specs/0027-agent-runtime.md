# 0027 — Рояк as an agent runtime

Status: layer 1 built 13 December 2026; layer 2 built 19 December 2026

## Problem

Agent harnesses — Hermes Agent, OpenHands, aider and the like — plan, call tools, read the
results and try again, for minutes or hours. Each needs a language model behind an
OpenAI-compatible endpoint, and a lab has no such endpoint unless one PC serves it to
everyone. Рояк already runs the models on its agents (spec 0025's writers); what is
missing is the door: a harness pointed at Рояк should get its answers from whichever of
the network's computers holds the model and is free, so a room of PCs serves many agents
at once.

What the harnesses expect, from their own documentation (12–13 December 2026):

| | Hermes Agent | OpenHands | aider |
|---|---|---|---|
| API | `POST /v1/chat/completions`; `GET /models` to discover models | OpenAI-compatible; `GET /v1/models` for the model's id | OpenAI-compatible |
| Configured by | `model.provider: custom`, `model.base_url`, `model.api_key` | base URL and API key in its settings | `OPENAI_API_BASE`, `OPENAI_API_KEY` |
| Tool calls | required (llama.cpp's `--jinja`) | recommended | — |
| Context | at least 64,000 tokens | at least 22,000; 32,768 recommended | — |

## What (layer 1)

**Endpoints** on the coordinator, under `/v1`:
- `GET /v1/models` — the catalog's models (`templates/code/catalog.json`) that at least one
  connected device of the caller's network holds now.
- `POST /v1/chat/completions` — an OpenAI chat request: `model`, `messages`, and
  `tools`, `tool_choice`, `temperature`, `max_tokens` and the like passed through as they
  are. The answer is llama-server's own, so tool calls come back as `tool_calls`. With
  `"stream": true`, the answer comes as server-sent events: one chunk with the whole
  message, then `[DONE]` (true token streaming is a later layer).

**Who may ask.** A network's API key (`Authorization: Bearer swk_…`), as the REST API
already accepts. **Private networks only**: a prompt goes to the device that answers it,
and on a private network those are the network's own computers; on the public network
they would be strangers', so the public network and its submit token are refused (403).

**How a request runs.** As a job of a template `chat`: one unit, quorum 1 (a model's text
cannot be compared between devices; the harness and its tests judge it), needing
`model:<id>` like spec 0025's write units, never a honeypot, and **ahead of every other
unit** of its network, since a person or an agent is waiting. The coordinator waits for
the unit (at most 10 minutes) and returns its output. The agent sends the request to its
llama-server unchanged (without `stream`), and a model that does not load makes it unfit
for the job, as for writing. Jobs are kept like others, so the network's console shows
each request; prompts stay in the network's database.

**Context.** The agent's `--context TOKENS` sets each llama-server slot's context (default
8,192, as for writing); 65,536 for Hermes.

## Which device answers (13 December, after the first real run)

A harness sends the whole conversation with every turn: Hermes's instructions and tools
alone are 12,000 tokens. The device that answered the previous turn holds that prefix in
llama-server's cache and reads only what is new (Hermes on King: 52 s for the first
turn, 5–8 s for the next); any other device reads it all again. So:

- **A conversation stays on its device.** Each chat job keeps a chain hash of its
  messages: h₀ from the model, hᵢ = SHA-256(hᵢ₋₁ ‖ message i). A request whose messages
  begin with an earlier request's (the longest such, within an hour) is a turn of the
  same conversation, and the device that answered that one is preferred. Of several equally
  long, the newest counts *(until 26 December the oldest did)*.
- **A new conversation goes to the least busy device**: of the network's connected
  devices that hold the model and are not unfit for it, the one with the fewest model
  units out; on a tie one not measured yet, else the fastest (median tokens per second of
  its recent answers). Two harnesses at once land on two computers. *(Until 26 December
  unmeasured devices came last: on that day's run the ThinkPad answered first, at 6.8
  tokens/s, and King, never measured, got nothing.)*
- **Preferred, not bound.** Other devices may take the request after 10 s, or at once if
  the preferred device is gone; a preference never makes a request wait for a device
  that is not connected.

## Acceptance criteria

1. `GET /v1/models` lists the models the network's connected devices hold; nothing for a
   network without them.
2. A chat request through Рояк returns the same shape as llama-server's, tool calls
   included; with `stream: true`, valid server-sent events ending in `[DONE]`.
3. The public network, a missing key and a wrong key are refused.
4. A chat unit is claimed before units of other jobs of the network.
5. A real harness (Hermes Agent or aider) completes a coding task against Рояк, with the
   answers coming from more than one computer. *(13 December: two Hermes Agent sessions
   at once on King and the ThinkPad, each conversation on its own computer; both tasks'
   tests pass.)*
6. A request the model refuses returns its refusal (4xx) at once; with no connected
   device able to run the model, a request ends with 503 within about ten seconds; a
   request whose harness hangs up is cancelled.
7. Turns of one conversation go to the device that answered the previous turn; two
   conversations at once go to two devices when two are free; a preferred device that
   leaves does not hold a request up.

## How it is verified

Coordinator tests with a simulated device that answers chat units (criteria 1–4); the
harness live on the owner's machines (criterion 5), in `docs/measurements.md`.

## Layer 2: the harness's tests on the swarm (19 December 2026)

A harness runs its tools on the computer it runs on. What Рояк adds is what one computer
cannot do: try **several versions at once** and have every result **computed twice and
compared**. So the tool it offers is the coding loop's slowest and most trusted step,
running tests.

**How a harness reaches it: MCP.** Hermes Agent, OpenHands, Claude Code and most other
harnesses take tools from MCP servers. The coordinator is one, at `POST /v1/mcp`
(Streamable HTTP, JSON answers, no session: each request stands alone), with the same
keys and the same rule as layer 1: a private network's API key (or a session and
`x-swarm-network`), never the public network, since the code would run on strangers'
computers. An `Origin` header that is not the coordinator's own is refused (MCP's rule
against DNS rebinding). JSON-RPC methods: `initialize`, `ping`, `tools/list`,
`tools/call`; notifications are acknowledged with 202.

**The tool `run_tests`.**
- Input: `solutions`, 1 to 16 versions of `solution.py`, and `tests`, a Python source
  with `test_*` functions that sees the solution's names (as spec 0025's check units).
- Runs as a `pytest` job of the caller's network, one unit per version: the versions run
  in parallel on as many of the network's devices with the sandbox, each unit on two
  devices whose outputs must be equal (the network's quorum; honeypots as for any job).
- Returns, per version, the tests passed out of all, whether it is solved, and each
  failing test's message; as text for the model and as structured content.
- Waits at most 5 minutes; ends at once with an error the model can read when fewer
  connected devices have the sandbox than the quorum needs (for 10 s); a caller that
  hangs up cancels the job, and its devices stop (spec 0029).
- Each call is a job in the network's console, like any other.

Not in this layer: running arbitrary programs for their output (a harness has its own
terminal, and output cannot be compared as a verdict can), searching, and files other
than `solution.py`.

## Acceptance criteria (layer 2)

8. `initialize`, `tools/list` and `ping` answer as MCP says; an unknown method is a
   JSON-RPC error; notifications get 202 with no body.
9. The public network, a missing or unknown key, and a foreign `Origin` are refused.
10. `run_tests` with three versions returns each one's verdict, decided by two devices
    each; a wrong version is reported with its failing test's message.
11. With no device that has the sandbox, the call ends within about 10 s with a
    readable error; a caller who leaves cancels the job.
12. A real harness calls `run_tests` through Рояк and acts on the result. *(26 December:
    Hermes Agent on Qwen4 wrote two versions, had both run and saved the one it chose.)*

## Later layers

3. One agent made of many computers: sub-agents on several machines, checked
   and merged; the split model (spec 0017) as the brain for models too large for one.
