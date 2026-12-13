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
OPENAI_API_KEY=swk_... hermes
```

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
