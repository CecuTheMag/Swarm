// Sequence alignment (spec 0024, phase 2): Smith-Waterman with affine gaps on the GPU.
// GPU port of `kernels::sw::align` (crates/kernels/src/sw.rs): the same recurrence in the
// same i32 arithmetic, so every score and end equals the CPU's; templates/sw/vectors.json
// checks it before use.
//
// One workgroup per database sequence. A dispatch covers one block of 64 query rows for
// every sequence of the batch: thread t owns row `row_start + t` and sweeps the
// sequence's columns along anti-diagonals (at anti-diagonal d it computes column d - t), taking
// H and F of the row above from thread t - 1 through workgroup memory. The block's
// first row reads the row above from `edge`, its last row writes its own there for the
// next dispatch; the two halves of `edge` alternate (`flip`) so no dispatch reads what
// it writes. The best cell is kept per sequence in `state`; the CPU's tie rule (the first
// best cell in row-major order, query position first) is applied by comparing positions.

struct Params {
  query_len: u32,
  row_start: u32,
  open: i32,        // gap open + extend: the cost of a gap's first letter
  extend: i32,
  letters: u32,     // codes in the alphabet (rows of `matrix`)
  flip: u32,        // which half of each sequence's edge this dispatch reads
  _pad0: u32,
  _pad1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
// letters × letters substitution scores.
@group(0) @binding(1) var<storage, read> matrix: array<i32>;
// The query's codes, four per word (little-endian bytes).
@group(0) @binding(2) var<storage, read> query: array<u32>;
// The batch's sequences' codes, four per word, each starting at a word boundary.
@group(0) @binding(3) var<storage, read> codes: array<u32>;
// Per sequence: its first word in `codes`, its length, its first column in `edge`.
@group(0) @binding(4) var<storage, read> spans: array<vec4<u32>>;
// Per sequence and column: H and F of a block's last row, in two halves of 2 × length.
@group(0) @binding(5) var<storage, read_write> edge: array<i32>;
// Per sequence: best score, its query end, its sequence end (1-based; 0, 0, 0 for none).
@group(0) @binding(6) var<storage, read_write> state: array<u32>;

const W: u32 = 64u;
const NEG: i32 = -1073741824; // i32::MIN / 2, as the CPU starts its gaps

var<workgroup> above_h: array<i32, 64>;
var<workgroup> above_f: array<i32, 64>;
var<workgroup> best_score: array<u32, 64>;
var<workgroup> best_row: array<u32, 64>;
var<workgroup> best_col: array<u32, 64>;
var<workgroup> table: array<i32, 625>;

fn letter(words: u32, at: u32) -> u32 {
  return (words >> ((at & 3u) * 8u)) & 0xffu;
}

// Whether (s1, i1, j1) comes before (s2, i2, j2): higher score, then the first cell.
fn better(s1: u32, i1: u32, j1: u32, s2: u32, i2: u32, j2: u32) -> bool {
  return s1 > s2 || (s1 == s2 && s1 > 0u && (i1 < i2 || (i1 == i2 && j1 < j2)));
}

@compute @workgroup_size(64)
fn main(@builtin(workgroup_id) wid: vec3<u32>, @builtin(local_invocation_id) lid: vec3<u32>) {
  let s = wid.x;
  let t = lid.x;
  let span = spans[s];
  let len = span.y;
  let n = params.query_len;
  let letters = params.letters;
  for (var k = t; k < letters * letters; k += W) {
    table[k] = matrix[k];
  }
  let rows = min(W, n - params.row_start);
  let i = params.row_start + t;           // 0-based query row of this thread
  let row_in_block = t < rows;
  var q = 0u;
  if (row_in_block) {
    q = letter(query[i >> 2u], i);
  }
  let half_len = 2u * len;
  let read_at = span.z * 4u + params.flip * half_len;
  let write_at = span.z * 4u + (1u - params.flip) * half_len;
  let first_block = params.row_start == 0u;

  var left = 0;       // H[i][j-1]
  var e = NEG;        // E[i][j-1]
  var diagonal = 0;   // H[i-1][j-1]
  var my_best = 0u;
  var my_col = 0u;
  workgroupBarrier();

  let sweeps = len + rows - 1u;
  for (var d = 0u; d < sweeps; d++) {
    let j = d - t;                     // wraps for d < t: then j >= len
    let live = row_in_block && d >= t && j < len;
    var up = 0;
    var f_up = NEG;
    if (live) {
      if (t == 0u) {
        if (!first_block) {
          up = edge[read_at + 2u * j];
          f_up = edge[read_at + 2u * j + 1u];
        }
      } else {
        up = above_h[t - 1u];
        f_up = above_f[t - 1u];
      }
    }
    workgroupBarrier();
    if (live) {
      let c = letter(codes[span.x + (j >> 2u)], j);
      e = max(left - params.open, e - params.extend);
      let f = max(up - params.open, f_up - params.extend);
      let h = max(max(diagonal + table[q * letters + c], e), max(f, 0));
      diagonal = up;
      left = h;
      above_h[t] = h;
      above_f[t] = f;
      // Along one row the first best column wins: only a strictly better one replaces it.
      if (h > 0 && u32(h) > my_best) {
        my_best = u32(h);
        my_col = j + 1u;
      }
      if (t == rows - 1u) {
        edge[write_at + 2u * j] = h;
        edge[write_at + 2u * j + 1u] = f;
      }
    }
    workgroupBarrier();
  }

  // The block's best: the threads' bests, by score, then row, then column.
  best_score[t] = my_best;
  best_row[t] = select(0u, i + 1u, my_best > 0u);
  best_col[t] = my_col;
  workgroupBarrier();
  if (t == 0u) {
    var b = 0u;
    var bi = 0u;
    var bj = 0u;
    if (!first_block) {
      b = state[s * 3u];
      bi = state[s * 3u + 1u];
      bj = state[s * 3u + 2u];
    }
    for (var k = 0u; k < W; k++) {
      if (better(best_score[k], best_row[k], best_col[k], b, bi, bj)) {
        b = best_score[k];
        bi = best_row[k];
        bj = best_col[k];
      }
    }
    state[s * 3u] = b;
    state[s * 3u + 1u] = bi;
    state[s * 3u + 2u] = bj;
  }
}
