# Agent harnesses on Рояк

Рояк answers OpenAI's chat API for a **private network** (spec 0027): an agent harness
pointed at it gets its answers from whichever of the network's computers holds the model
and is free. The public network is refused, since its devices are strangers'.

## What you need

- A private network with at least one device that holds a catalog model:
  `swarm-agent --join <code> --model <dir> --context 65536` (Hermes Agent wants at least
  64k tokens of context; other harnesses less).
- An API key of that network (console → API keys); it starts with `swk_`.
- The base URL: `https://<your coordinator>/v1`.

`GET /v1/models` with the key lists the models the network's devices hold now.

## Hermes Agent

```yaml
# ~/.hermes/config.yaml
model:
  provider: custom
  default: qwen4-35b-a3b-ud-iq2_xxs
  base_url: https://<your coordinator>/v1
  context_length: 65536
```

```bash
OPENAI_API_KEY=swk_... hermes --reasoning low
```

Hermes asks for `reasoning_effort: "medium"` by default, which Qwen4's chat template does
not have (it has low, high and xhigh): give it `--reasoning low` or `high`. Without it
every request comes back as the model's refusal, a 400 with that message.

On a GPU with 8 GB, keep the model's experts on the CPU so the 64k context fits:
`swarm-agent run … --context 65536 --llama-arg=--n-cpu-moe --llama-arg=99`.

## aider

```bash
OPENAI_API_BASE=https://<your coordinator>/v1 OPENAI_API_KEY=swk_... aider --model openai/qwen4-35b-a3b-ud-iq2_xxs
```

## OpenHands

Settings → LLM → advanced: model `openai/qwen4-35b-a3b-ud-iq2_xxs`, base URL
`https://<your coordinator>/v1`, API key `swk_...`.

## Trying it without a GPU

`sim-worker --join <code> --model qwen4-35b-a3b-ud-iq2_xxs` joins a device that holds
the model in name only: it calls the first tool it is offered once, then echoes. That is
enough to check that a harness talks to Рояк, not to do work.

## What to expect

- Each request is a job in the network's console, answered by one device (no quorum: a
  model's text cannot be compared between devices; the harness's own tests judge it).
- Requests go ahead of the network's other work. Several harnesses at once spread over
  the devices that hold the model, two requests per device.
- `stream: true` is answered with the whole message in one event, then `[DONE]`.
- A request the model refuses comes back at once as its refusal (400). If no connected
  device can run the model, the request ends with 503 within about ten seconds; if the
  harness hangs up, its request is cancelled.

## The harness's tests on the swarm (MCP)

Рояк is also an MCP server, at `https://<your coordinator>/v1/mcp`, with the same key.
Its one tool, `run_tests`, takes up to 16 versions of `solution.py` and one test file
(`test_*` functions that see the solution's names). The versions run at the same time on
the network's computers that have the Python sandbox (`swarm-agent` with Python on),
and each version's verdict is computed by two of them that must agree. The answer gives,
per version, the tests passed, whether it is solved and each failing test's message.

Hermes Agent:

```yaml
# ~/.hermes/config.yaml
mcp_servers:
  swarm:
    url: https://<your coordinator>/v1/mcp
    headers:
      Authorization: "Bearer swk_..."
    timeout: 900
```

`hermes mcp test swarm` should show `run_tests` and `build_module`. Other harnesses that take MCP servers
over HTTP (OpenHands, Claude Code) are configured the same way: the URL and an
`Authorization: Bearer` header.

- Each call is a job in the network's console. A call waits at most 5 minutes.
- With fewer than two connected computers that have the sandbox, the call ends after
  about ten seconds with an error the model can read; if the harness hangs up, the job is
  cancelled and the computers stop.
- Like chat, private networks only: the code runs on the network's own computers.

### `build_module`: one agent made of many computers

The second tool (spec 0035) hands a whole goal to the network: a model plans it in parts,
the parts are written at the same time on different computers, each checked by two
others, then merged into one module and tested as a whole, with one repair if the whole
fails. Give `goal` in words and, if you have them, `tests` the module must pass. It takes
minutes (set the server's `timeout` to 900 in Hermes); the answer is the module, whether it
passes, and which computer wrote and checked each part. The same runs can be started and
followed in the console under „Екипи“, or through `POST /api/networks/{id}/teams`.
