# 0028 — Images made by the swarm

Status: phase 1 built with simulated devices (19 December 2026); the tolerance measured on three graphics cards (26 December 2026): it does not hold as designed, so no real model is in the catalog yet, and the console shows the option only once one is (27 December). The switch `ai_images` hides it whatever the catalog holds

## Problem

A class wants 50 illustrations for a school magazine, one per article. One computer with a
graphics card makes one picture in seconds to a minute; a lab, or the phones in the room,
make many at once. Рояк already spreads language-model requests over devices (spec 0017)
and checks results it cannot compare bit for bit (the near-tie rule); images are the next
such work, and the one a room sees at once.

## What

**Many images, one per device**, never one image split across devices: diffusion works on
the whole picture at every step, so tiles made on different devices would not join.

**The template `img`.**
- Job: a model of `templates/img/catalog.json`, 1 to 500 prompts, a size (512×512 by
  default; 256 to 1024, multiples of 64), steps (the model's default), and a seed. Unit:
  one prompt and its seed (the job's seed plus the prompt's index).
- Output: the image as PNG, at most 4 MB, of exactly the size asked; the device's
  generation time.
- Result: the images in prompt order, kept as blobs; the live view becomes a gallery that
  fills as units are decided.

**Who makes them.**
- Phase 1, **native agents** with `stable-diffusion.cpp`'s server, pinned and fetched
  like llama-server (spec 0025, phase 5: one build, an archive per platform by size and
  SHA-256; release `master-1263-a4c03b6` has macOS arm64, Linux x64 with Vulkan and
  Windows x64 with Vulkan). The model's GGUF files are pinned in the catalog by hash, as
  the code catalog's are; an agent offers `img:<model>` when it holds them
  (`--image-model DIR`). Whether the same prompt, seed and model give nearly the same
  picture on any graphics card is what the measurement of T below finds out.
- Phase 2, **browsers**: SD-Turbo through ONNX Runtime Web on WebGPU, where the device's
  memory allows (measured per device first; many phones will not have it).

**Checking an image.** Pictures from two graphics cards differ in their last bits, so
they cannot be compared exactly; they can be compared closely:
- Two devices make each unit (the network's quorum). Each image is reduced to 64×64
  grey (an average over each block) and the mean absolute difference of the two, from 0
  to 1, is computed. At or under a tolerance T they agree; above it a third device breaks
  the tie, as for any disagreement.
- T is **measured before it is used**: on the owner's machines (King's RTX 4060, the
  ThinkPad's Radeon, the MacBook's M1 Max), the difference between honest images of the
  same prompt and seed across devices, against the difference between images of the same
  prompt with another seed, of another prompt, and with fewer steps. T goes between the
  largest honest difference and the smallest dishonest one; if they overlap, phase 1 runs
  with quorum 1 and says so, instead of a check that does not hold.
- Honeypots: units whose images were decided before, compared the same way.

## As built (19 December 2026)

- `templates/img/catalog.json` pins sd-server `master-1263-a4c03b6` (macOS arm64, Linux
  x64 Vulkan, Windows x64 Vulkan: size and the SHA-256 GitHub publishes) and holds one model
  so far, `test-sketch`: no weights, accepted only where test models are on, drawn by
  simulated devices. A real model enters the catalog with its files' hashes **and its
  measured T**, never before.
- The coordinator's template checks each picture (base64 PNG, at most 3 MB, exactly the
  size asked, decoded within a memory bound fixed by the largest size) and compares two by
  their 64×64 grey copies against the model's T. A worker message may now be as large as
  the largest picture (about 4.1 MB, was 512 KB).
- `GET …/jobs/{job}/pictures` lists the prompts whose picture is decided;
  `GET …/jobs/{job}/pictures/{index}` serves one. The console has „Картини с ИИ“ in the
  job form (when language-model jobs are on) and a gallery that fills as pictures are
  decided.
- The agent: `--image-model DIR` checks the model's files (hashes remembered, as for the
  code model), fetches the pinned sd-server as llama-server is, starts it at the first
  unit with each file under its option (`--diffusion-model`, `--vae`, `--llm`,
  `--clip_l`, `--t5xxl`), waits for `/sdcpp/v1/models/status`, and asks
  `POST /sdapi/v1/txt2img` (prompt, negative_prompt, size, steps, cfg_scale, seed,
  sampler_name); the base64 PNG it answers is the unit's output. It stops after 5 minutes
  without work, and a unit called off (spec 0029) drops its request.
- `sim-worker --image-model test-sketch` draws a picture from the prompt and seed with its
  own noise in the last bits (as another graphics card would), so agreement goes through
  the tolerance, never through equal bytes.
- Not checked yet: the agent with the real sd-server and a real model (King), the zip's
  layout on macOS (CI has no Apple-silicon runner), and T itself.

## The tolerance, measured (26 December 2026)

FLUX.2 Klein 4B (Apache-2.0, 4 steps, 512×512) with the pinned sd-server drew 12 prompts on
King's RTX 4060, the ThinkPad's Radeon and the MacBook's M1 Max
([measurements](../measurements.md#images-on-three-graphics-cards-spec-0028)). Honest pictures of one
unit differ by up to 0.109. A picture of another prompt differs by at least 0.177, but
another seed by as little as 0.024 and one step fewer by 0.005. **They overlap**: one T
catches a picture of something else, not another seed or skipped steps. By the rule above
the check does not hold, and criterion 2 is not met.

Why honest pictures part: sd-server picks its attention and convolution code by a speed
probe on each card, and computes in 16 bits where it can. With the choices fixed
(`--attn-type off --linear-type raw`, `GGML_VK_DISABLE_F16=1`) the largest honest
difference on four prompts fell to 0.039, still above the least of another seed: a yellow
flower on white hardly changes with the seed. Divided by the picture's own contrast the two
sides part (honest at most 0.21, another seed at least 0.28), but that measure was picked
on these same pictures, so it needs new ones before it is believed.

Next: the fixed choices and the contrast measure on new prompts. If they part there too,
the model enters the catalog with that T; if not, with quorum 1, and the console says that
pictures are not checked. Skipped steps stay uncaught either way.

**Done on 27 December 2026** ([the run](../gates-january.md#images-the-run-27-december-2026)): on 12
new prompts honest pictures and another seed part cleanly (at most 0.134 among three cards, at least 0.371), one step
fewer is caught 6 times of 12. Criterion 2 is still not met, for the skipped steps alone.

## Acceptance criteria

1. A job of 20 prompts on two agents with the model makes 20 images of the asked size, in
   prompt order, shown in the gallery as they are decided.
2. The same unit made on two different graphics cards agrees under T; an image of another
   seed, another prompt or fewer steps does not (the measurement above, in
   `docs/measurements.md`).
3. A device that returns a wrong image is outvoted and loses standing, as for any template.
4. An agent with another model file, or another sd.cpp build, is refused the units.
5. The pinned sd.cpp is fetched and checked as llama-server is; a tampered archive is
   refused.

## How it is verified

Coordinator tests with simulated devices that draw images from prompt and seed (criteria
1, 3, 4); unit tests of the comparison; the agent's fetch as for llama-server (criterion
5); the measurement of T on the owner's machines with the real model (criterion 2) before
any claim about checking images.

## Owner needs

King and the ThinkPad on (the image models are on King: FLUX.3 Image Klein and Qwen-Image
2.1 Turbo, GGUF), and the MacBook's SSD for the third card. Model licences checked before a
model enters the catalog.

## Not in this spec

Image to image, upscaling, video, one image split across devices.
