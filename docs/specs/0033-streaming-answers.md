# 0033 — Answers that stream

Status: built (14 December 2026, docs/measurements.md)

## Problem

A chat request through Рояк (spec 0027) comes back whole: the device's model writes for
5 to 50 seconds, and the harness or the app shows nothing until the last word. On a
stage, half a minute of a spinner looks like a hang; in the app's agent (spec 0032) the
person cannot tell a long answer from a stuck one. `stream: true` today sends the whole
answer as one chunk at the end.

## What

Tokens go from the device's model to whoever asked, as they are written.

- **Device.** The agent asks llama-server for a stream, sends each piece to the
  coordinator as a `partial` message (an OpenAI `delta`: `content`, or
  `reasoning_content` for a model's thinking), and when the model is done sends the
  whole answer as the unit's `result`, as before. Results, checks and records do not
  change. A device sends `partial` only to a coordinator whose `welcome` says it takes
  them (`partials: true`), so old coordinators and new agents, and new coordinators and
  old agents, still work together; with an old agent the answer simply comes whole.
- **Coordinator.** For a request with `stream: true`, the response starts at once as
  server-sent events. Each `partial` of the job's unit becomes a `chat.completion.chunk`
  with that delta; the final `result` adds what the deltas did not carry (tool calls,
  the end of the text, the finish reason, `timings`), then `[DONE]`. Partials are not
  stored and not checked: they are a preview of the one answer that is. While nothing
  comes, a comment line every 10 s keeps proxies from closing the connection and shows
  at once when the caller has gone (the job is then cancelled, as today). Errors after
  the start arrive as an `error` event. Without `stream`, nothing changes.
- **App.** The agent's turns are requested with `stream: true`; the text appears as it is
  written, the model's thinking in a dimmed line, and a turn's answer is assembled from
  the stream exactly as the non-streamed one was.

Partials from a unit's earlier holder (a device that left, its unit given to another) are
dropped: only the lease that holds the unit now speaks.

## Not in this spec

Streaming the language-model jobs of spec 0017 (many prompts, checked by a quorum) and
the code template's writing rounds; resuming a stream after the caller's connection drops.

## Acceptance criteria

1. With a streaming device, a `stream: true` request gets its first content chunk before
   the device's result, and the chunks' text joined equals the answer's content.
2. Tool calls and the finish reason arrive at the end, in OpenAI's streaming shape, and an
   OpenAI client (the app, Hermes Agent) assembles the same message as without streaming.
3. A device of an older version (no partials) and a coordinator of an older version (no
   `partials` in `welcome`) both still answer, whole.
4. A caller that hangs up mid-stream cancels the job.
5. In the app, the text of a turn appears while the model writes it.

## How it is verified

Coordinator tests with a streaming stand-in device (`sim-worker`): the order of chunks,
their text, tool calls at the end, an old device, a caller that hangs up. Agent tests of
the stream reader against recorded llama-server output. The app's assembly of a stream in
TypeScript or Rust tests. A run on King with the real model: time to the first token
against the time to the whole answer.
