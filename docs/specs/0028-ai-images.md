# 0028 — Images made by the swarm

Status: spec (19 December 2026); after spec 0027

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
  (`--image-model DIR`). Noise is made on the CPU (`--rng std_default`), so the same prompt,
  seed and model give nearly the same picture on any graphics card.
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
