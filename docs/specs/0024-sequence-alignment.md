# 0024 — Sequence alignment

Status: built, phases 1 and 2 (10 December 2026)

## Problem

The jury asked for real science on the swarm. The cheapest real science that fits a
volunteer grid exactly is **sequence search**: given a few query sequences (a protein, a
gene) and a database of known sequences, find the database entries most similar to each
query, and show how they line up. Biologists run it every day (BLAST is the famous
heuristic for it); the exact algorithm, Smith-Waterman, is slow on one computer because it
compares every letter of the query with every letter of the database — which is exactly
the kind of work that splits into thousands of independent pieces.

It also fits our verification perfectly: Smith-Waterman scores are **integers**, so two
devices computing the same piece must agree bit for bit (spec 0004's exact quorum), and
the coordinator can re-score any claimed hit cheaply.

## What

A template `sw` (version 1): **local alignment with affine gaps** (Smith-Waterman with
Gotoh's gap model), exact, integer.

**Scoring.** Two alphabets, each with the defaults of the NCBI BLAST programs, so results
can be compared with what biologists know:

| | `dna` | `protein` |
|---|---|---|
| Letters | A C G T; anything else is read as N | the 24 of BLOSUM62 (20 amino acids, B, Z, X, `*`); anything else is read as X |
| Substitution | match +2, mismatch −3; N against anything −3 | BLOSUM62 |
| Gap of length *k* | costs 5 + 2·*k* | costs 11 + 1·*k* |

Lower case is read as upper case. The score of a local alignment is never below 0; an
empty alignment scores 0.

**A job** (`POST /api/jobs`, template `sw`):

| Field | |
|---|---|
| `alphabet` | `dna` or `protein` |
| `queries` | up to 100 `{name, sequence}`, each sequence 1–10,000 letters |
| `database` | FASTA text, up to 16 MB and 200,000 sequences, each 1–100,000 letters; stored once as a blob and served by its SHA-256 (`/api/blobs/<sha256>.json`, the route timetables use), and kept with the job only as its hash and counts |
| `top` | hits kept per query, 1–50 (default 10) |

**Units.** Each unit is one query against a contiguous range of database sequences,
sized to about 2·10⁸ cells (query length × letters in the range), so a unit takes a
second or two on one core of a laptop. Every (query, database sequence) pair is in
exactly one unit. Unit parameters: the database's hash, the query (inline), the range
`[first, last)`, the alphabet and `top`.

**Unit output.** The unit's best hits, at most `top`: for each, the database sequence's
index, the score, and where the best alignment ends in the query and in the database
sequence (the first such cell in row-major order when several tie). Sorted by score
(highest first), then by index. Hits scoring 0 are left out.

**Checks.**
- Every result is checked for form: indices inside the range, scores positive and
  sorted, ends inside the sequences, no more than `top`.
- The coordinator **re-scores the best hit** of every result itself (one pair: at most
  10⁹ cells in the worst case, far less in practice) and refuses a result whose claim it
  cannot reproduce. A cheater cannot invent a better hit.
- Two devices must agree exactly (spec 0004). A device that leaves hits out disagrees
  with an honest one; honeypots (copies of verified units) catch it too.

**Result.** For each query, the best `top` hits across all units (score, then index),
with the database sequence's name and length. The alignment of a hit is computed when
someone asks for it (`GET …/jobs/{job}/alignment?query=&hit=`), by traceback over one
byte per cell of the region before its end, for at most 5·10⁷ cells (otherwise the score
and the ends alone): the aligned rows, identities, positives (letters with a positive
substitution score) and gaps. Computing them for every hit at the job's end would hold
the finishing transaction for seconds.

**Engines.**
- **Phase 1 (CPU everywhere):** the reference kernel in `crates/kernels` (Rust), run
  natively by the agent and `sim-worker`, and in the browser as WebAssembly
  (`kernels-wasm`) on the CPU pool, one unit per thread, as timetables do.
- **Phase 2 (GPU):** a WGSL kernel, one invocation per database sequence (inter-sequence
  parallelism), in the browser and the agent through `wgpu`; integer arithmetic, so it
  must equal the CPU kernel exactly on every vector. Not before phase 1 is measured.

**Known answers.** `templates/sw/vectors.json`: pairs and their scores and end positions,
produced by an independent implementation (Biopython's `PairwiseAligner`, with the
scoring above) by `scripts/sw-vectors.py`, and committed. The Rust kernel must match
every vector; the browser's compute worker and the agent check them before taking
units, as for the other templates; the template's pinned hash is the hash of this file.

**Console.** The job page lists each query's hits (name, score, identity, length) and
shows an alignment in the usual three-row form (query, match line, database).

**Measured so far:** the reference kernel, one core of this Mac (M1 Max), release
build: about 300 million cells per second for both protein and DNA, so a unit of
2·10⁸ cells takes about 0.7 s natively.

**Phase 2, built (10 December).** `templates/sw/sw.wgsl`: one workgroup of 64 threads
per database sequence; a dispatch covers one block of 64 query rows, each thread one
row, sweeping the sequence's columns along anti-diagonals and passing H and F to the next
row through workgroup memory; a block's last row is kept for the next block in a buffer
whose two halves alternate. The CPU's tie rule becomes a comparison of positions, so the
results are the CPU's exactly. The agent runs it through `wgpu` and the browser through
WebGPU, with the database read and encoded by the Rust kernel (natively, or as
WebAssembly), and each checks all 73 known answers on its GPU before taking a unit,
keeping alignment on the CPU otherwise. A first version, one thread per sequence, was
exact but slower than one CPU core (about 240 M cells/s on the M1 Max: too few threads,
every cell through global memory); it was replaced before use.

Checked: the known answers on the M1 Max (Metal) and the RTX 4060 (Vulkan); the GPU
equal to the CPU kernel on 2 × 4 sets of 300 random sequences (DNA and protein, queries
of 1 to 2,500 letters, sequences of 1 to 3,050, ties included); the real search (10
*B. subtilis* proteins against the *E. coli* proteome) computed by the browser's GPU, with
a fresh agent's GPU computing 9 of the units again: all agreed, and the job's result is
byte for byte the one the CPU run gave. Speeds in docs/measurements.md.

## Acceptance criteria

1. The Rust kernel reproduces every vector (score and both ends) from Biopython, for DNA
   and protein, including ties, sequences with N or X, and empty alignments.
2. The browser (WebAssembly) and the agent (native) produce identical outputs for the
   same units; a coordinator test with two simulated workers completes a job exactly.
3. The split covers every (query, sequence) pair exactly once, and the job's result
   equals a brute-force run of the reference kernel over all pairs.
4. A result claiming a better hit than the data allow is refused; one leaving a hit out
   loses the quorum.
5. Measured, in `docs/measurements.md`: cells per second per core, native and in the
   browser, on this Mac, and a real search (a public protein set, Swiss-Prot or a
   proteome under CC BY 4.0, downloaded by a script, not committed) timed on the swarm.
6. The console shows the hits and their alignments.

## How it is verified

`cargo test` (kernel against the vectors; split, checks and aggregation), a coordinator
end-to-end test with simulated workers, Vitest for the WebAssembly path against the same
vectors, a cheating test, and a measured run on this Mac's agent and browser.

## Not in this spec

Heuristic search (BLAST's seeds), multiple alignment, translated search (DNA against
protein), statistics (E-values: they need the database's size and Karlin-Altschul
parameters; a later step can add them), and the GPU kernel (phase 2).
