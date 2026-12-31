//! Sequence alignment (spec 0024): Smith-Waterman local alignment with affine gaps
//! (Gotoh), exact, in integers, so every device computes the same answer.
//!
//! Scoring is NCBI BLAST's defaults: DNA +2/−3 with gaps of 5 + 2·k, protein BLOSUM62
//! with gaps of 11 + 1·k. Sequences are read upper case; a letter outside the alphabet
//! is read as N (DNA) or X (protein).

/// The two alphabets of the template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alphabet {
    Dna,
    Protein,
}

/// DNA letters in code order; anything else is N (code 4).
const DNA_LETTERS: &[u8; 4] = b"ACGT";
const DNA_N: u8 = 4;

/// BLOSUM62's letters in code order (NCBI's): the 20 amino acids, B, Z, X and `*`.
pub const PROTEIN_LETTERS: &[u8; 24] = b"ARNDCQEGHILKMFPSTWYVBZX*";
const PROTEIN_X: u8 = 22;

/// BLOSUM62, rows and columns in [`PROTEIN_LETTERS`] order (generated from Biopython's
/// copy of NCBI's matrix; `templates/sw/vectors.json` carries it, and a test compares).
pub const BLOSUM62: [[i8; 24]; 24] = [
    [
        4, -1, -2, -2, 0, -1, -1, 0, -2, -1, -1, -1, -1, -2, -1, 1, 0, -3, -2, 0, -2, -1, 0, -4,
    ],
    [
        -1, 5, 0, -2, -3, 1, 0, -2, 0, -3, -2, 2, -1, -3, -2, -1, -1, -3, -2, -3, -1, 0, -1, -4,
    ],
    [
        -2, 0, 6, 1, -3, 0, 0, 0, 1, -3, -3, 0, -2, -3, -2, 1, 0, -4, -2, -3, 3, 0, -1, -4,
    ],
    [
        -2, -2, 1, 6, -3, 0, 2, -1, -1, -3, -4, -1, -3, -3, -1, 0, -1, -4, -3, -3, 4, 1, -1, -4,
    ],
    [
        0, -3, -3, -3, 9, -3, -4, -3, -3, -1, -1, -3, -1, -2, -3, -1, -1, -2, -2, -1, -3, -3, -2,
        -4,
    ],
    [
        -1, 1, 0, 0, -3, 5, 2, -2, 0, -3, -2, 1, 0, -3, -1, 0, -1, -2, -1, -2, 0, 3, -1, -4,
    ],
    [
        -1, 0, 0, 2, -4, 2, 5, -2, 0, -3, -3, 1, -2, -3, -1, 0, -1, -3, -2, -2, 1, 4, -1, -4,
    ],
    [
        0, -2, 0, -1, -3, -2, -2, 6, -2, -4, -4, -2, -3, -3, -2, 0, -2, -2, -3, -3, -1, -2, -1, -4,
    ],
    [
        -2, 0, 1, -1, -3, 0, 0, -2, 8, -3, -3, -1, -2, -1, -2, -1, -2, -2, 2, -3, 0, 0, -1, -4,
    ],
    [
        -1, -3, -3, -3, -1, -3, -3, -4, -3, 4, 2, -3, 1, 0, -3, -2, -1, -3, -1, 3, -3, -3, -1, -4,
    ],
    [
        -1, -2, -3, -4, -1, -2, -3, -4, -3, 2, 4, -2, 2, 0, -3, -2, -1, -2, -1, 1, -4, -3, -1, -4,
    ],
    [
        -1, 2, 0, -1, -3, 1, 1, -2, -1, -3, -2, 5, -1, -3, -1, 0, -1, -3, -2, -2, 0, 1, -1, -4,
    ],
    [
        -1, -1, -2, -3, -1, 0, -2, -3, -2, 1, 2, -1, 5, 0, -2, -1, -1, -1, -1, 1, -3, -1, -1, -4,
    ],
    [
        -2, -3, -3, -3, -2, -3, -3, -3, -1, 0, 0, -3, 0, 6, -4, -2, -2, 1, 3, -1, -3, -3, -1, -4,
    ],
    [
        -1, -2, -2, -1, -3, -1, -1, -2, -2, -3, -3, -1, -2, -4, 7, -1, -1, -4, -3, -2, -2, -1, -2,
        -4,
    ],
    [
        1, -1, 1, 0, -1, 0, 0, 0, -1, -2, -2, 0, -1, -2, -1, 4, 1, -3, -2, -2, 0, 0, 0, -4,
    ],
    [
        0, -1, 0, -1, -1, -1, -1, -2, -2, -1, -1, -1, -1, -2, -1, 1, 5, -2, -2, 0, -1, -1, 0, -4,
    ],
    [
        -3, -3, -4, -4, -2, -2, -3, -2, -2, -3, -2, -3, -1, 1, -4, -3, -2, 11, 2, -3, -4, -3, -2,
        -4,
    ],
    [
        -2, -2, -2, -3, -2, -1, -2, -3, 2, -1, -1, -2, -1, 3, -3, -2, -2, 2, 7, -1, -3, -2, -1, -4,
    ],
    [
        0, -3, -3, -3, -1, -2, -2, -3, -3, 3, 1, -2, 1, -1, -2, -2, 0, -3, -1, 4, -3, -2, -1, -4,
    ],
    [
        -2, -1, 3, 4, -3, 0, 1, -1, 0, -3, -4, 0, -3, -3, -2, 0, -1, -4, -3, -3, 4, 1, -1, -4,
    ],
    [
        -1, 0, 0, 1, -3, 3, 4, -2, 0, -3, -3, 1, -1, -3, -1, 0, -1, -3, -2, -2, 1, 4, -1, -4,
    ],
    [
        0, -1, -1, -1, -2, -1, -1, -1, -1, -1, -1, -1, -1, -1, -2, 0, 0, -2, -1, -1, -1, -1, -1, -4,
    ],
    [
        -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4, -4,
        1,
    ],
];

impl Alphabet {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "dna" => Some(Self::Dna),
            "protein" => Some(Self::Protein),
            _ => None,
        }
    }

    /// Letter codes of a sequence as the template reads it.
    pub fn encode(self, seq: &[u8]) -> Vec<u8> {
        seq.iter()
            .map(|&c| {
                let c = c.to_ascii_uppercase();
                match self {
                    Self::Dna => DNA_LETTERS
                        .iter()
                        .position(|&l| l == c)
                        .map_or(DNA_N, |p| p as u8),
                    Self::Protein => PROTEIN_LETTERS
                        .iter()
                        .position(|&l| l == c)
                        .map_or(PROTEIN_X, |p| p as u8),
                }
            })
            .collect()
    }

    /// The score of letter codes `a` and `b`.
    pub fn substitution(self, a: u8, b: u8) -> i32 {
        match self {
            Self::Dna => {
                if a == b && a != DNA_N {
                    2
                } else {
                    -3
                }
            }
            Self::Protein => i32::from(BLOSUM62[a as usize][b as usize]),
        }
    }

    /// A gap of length k costs `open + k · extend`.
    pub fn gap_open(self) -> i32 {
        match self {
            Self::Dna => 5,
            Self::Protein => 11,
        }
    }

    pub fn gap_extend(self) -> i32 {
        match self {
            Self::Dna => 2,
            Self::Protein => 1,
        }
    }

    /// Codes in the alphabet: 5 for DNA (with N), 24 for protein.
    pub fn letters(self) -> usize {
        match self {
            Self::Dna => 5,
            Self::Protein => 24,
        }
    }

    /// The substitution scores, `letters × letters`, row-major: the GPU kernel's table.
    pub fn matrix(self) -> Vec<i32> {
        let n = self.letters();
        (0..n)
            .flat_map(|a| (0..n).map(move |b| self.substitution(a as u8, b as u8)))
            .collect()
    }

    /// The substitution row of letter `a` against every code, for the inner loop.
    fn row(self, a: u8) -> [i32; 25] {
        let mut row = [0; 25];
        let n = match self {
            Self::Dna => 5,
            Self::Protein => 24,
        };
        for (b, r) in row.iter_mut().enumerate().take(n) {
            *r = self.substitution(a, b as u8);
        }
        row
    }
}

/// The best local alignment's score and where it ends: 1-based positions of its last
/// letters in the query and the database sequence, the first such cell in row-major
/// order (query position first) when several tie; 0 and 0 when nothing scores above 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Best {
    pub score: i32,
    pub query_end: u32,
    pub target_end: u32,
}

/// Reusable rows, so a unit aligning one query against many sequences allocates once.
#[derive(Default)]
pub struct Scratch {
    h: Vec<i32>,
    f: Vec<i32>,
}

/// Smith-Waterman with affine gaps over letter codes ([`Alphabet::encode`]): O(n·m)
/// time, O(m) memory.
pub fn align(alphabet: Alphabet, query: &[u8], target: &[u8], scratch: &mut Scratch) -> Best {
    let m = target.len();
    let open = alphabet.gap_open() + alphabet.gap_extend();
    let extend = alphabet.gap_extend();
    // h[j]: the previous row's H (then this row's, as it is overwritten); f[j]: the best
    // score ending with a gap in the target at column j (a vertical gap).
    scratch.h.clear();
    scratch.h.resize(m + 1, 0);
    scratch.f.clear();
    scratch.f.resize(m + 1, i32::MIN / 2);
    let (h, f) = (&mut scratch.h, &mut scratch.f);
    let mut best = Best::default();
    for (i, &q) in query.iter().enumerate() {
        let row = alphabet.row(q);
        let mut diagonal = 0; // H[i-1][j-1]
        let mut left = 0; // H[i][j-1]
        let mut e = i32::MIN / 2; // best ending with a gap in the query (horizontal)
        for j in 1..=m {
            let up = h[j]; // H[i-1][j]
            e = (left - open).max(e - extend);
            f[j] = (up - open).max(f[j] - extend);
            let score = (diagonal + row[target[j - 1] as usize])
                .max(e)
                .max(f[j])
                .max(0);
            diagonal = up;
            h[j] = score;
            left = score;
            if score > best.score {
                best = Best {
                    score,
                    query_end: i as u32 + 1,
                    target_end: j as u32,
                };
            }
        }
    }
    best
}

/// The three rows of an alignment, for showing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alignment {
    pub score: i32,
    /// 1-based, inclusive, in the query and the database sequence.
    pub query_start: u32,
    pub query_end: u32,
    pub target_start: u32,
    pub target_end: u32,
    /// The aligned letters with `-` for gaps, as the sequences were given.
    pub query_row: String,
    pub target_row: String,
    /// Columns of identical letters, of letters scoring above 0, and of gaps.
    pub identities: u32,
    pub positives: u32,
    pub gaps: u32,
}

/// Most cells [`traceback`] takes: one byte each.
pub const TRACEBACK_MAX_CELLS: u64 = 50_000_000;

// One byte per cell for the way back: where H came from (2 bits), and whether the
// horizontal and the vertical gap ending here were opened here or extended.
const FROM_ZERO: u8 = 0;
const FROM_DIAGONAL: u8 = 1;
const FROM_E: u8 = 2;
const FROM_F: u8 = 3;
const E_OPENED: u8 = 4;
const F_OPENED: u8 = 8;

/// How each cell of `query × target` (as codes) was reached, row by row.
fn ways_back(alphabet: Alphabet, query: &[u8], target: &[u8]) -> Vec<u8> {
    let (n, m) = (query.len(), target.len());
    let open = alphabet.gap_open() + alphabet.gap_extend();
    let extend = alphabet.gap_extend();
    let neg = i32::MIN / 2;
    let mut ways = vec![0u8; n * m];
    let (mut h, mut f) = (vec![0i32; m + 1], vec![neg; m + 1]);
    for i in 1..=n {
        let row = alphabet.row(query[i - 1]);
        let (mut diagonal, mut left, mut e) = (0, 0, neg);
        for j in 1..=m {
            let up = h[j];
            let mut way = 0;
            let (e_open, e_ext) = (left - open, e - extend);
            e = e_open.max(e_ext);
            if e_open >= e_ext {
                way |= E_OPENED;
            }
            let (f_open, f_ext) = (up - open, f[j] - extend);
            f[j] = f_open.max(f_ext);
            if f_open >= f_ext {
                way |= F_OPENED;
            }
            let d = diagonal + row[target[j - 1] as usize];
            // The same order as `align`'s max: diagonal, then E, then F, then 0.
            let score = d.max(e).max(f[j]).max(0);
            way |= if score == 0 {
                FROM_ZERO
            } else if score == d {
                FROM_DIAGONAL
            } else if score == e {
                FROM_E
            } else {
                FROM_F
            };
            ways[(i - 1) * m + (j - 1)] = way;
            diagonal = up;
            h[j] = score;
            left = score;
        }
    }
    ways
}

/// The best local alignment itself: the same score and end as [`align`] (the same
/// recurrence and tie rule), with its rows. Memory is one byte per cell of
/// `query[..end] × target[..end]`; None when that is above [`TRACEBACK_MAX_CELLS`].
pub fn traceback(alphabet: Alphabet, query: &[u8], target: &[u8]) -> Option<Alignment> {
    let (qc, tc) = (alphabet.encode(query), alphabet.encode(target));
    let best = align(alphabet, &qc, &tc, &mut Scratch::default());
    let (n, m) = (best.query_end as usize, best.target_end as usize);
    if (n as u64) * (m as u64) > TRACEBACK_MAX_CELLS {
        return None;
    }
    let ways = ways_back(alphabet, &qc[..n], &tc[..m]);
    #[derive(Clone, Copy, PartialEq)]
    enum In {
        H,
        E,
        F,
    }
    let (mut i, mut j) = (n, m);
    let (mut qr, mut tr) = (Vec::new(), Vec::new());
    let (mut identities, mut positives, mut gaps) = (0, 0, 0);
    let mut state = In::H;
    while i > 0 && j > 0 {
        let way = ways[(i - 1) * m + (j - 1)];
        match state {
            In::H => match way & 3 {
                FROM_ZERO => break,
                FROM_DIAGONAL => {
                    let s = alphabet.substitution(qc[i - 1], tc[j - 1]);
                    qr.push(query[i - 1]);
                    tr.push(target[j - 1]);
                    identities += u32::from(qc[i - 1] == tc[j - 1]);
                    positives += u32::from(s > 0);
                    i -= 1;
                    j -= 1;
                }
                FROM_E => state = In::E,
                _ => state = In::F,
            },
            In::E => {
                qr.push(b'-');
                tr.push(target[j - 1]);
                gaps += 1;
                j -= 1;
                if way & E_OPENED != 0 {
                    state = In::H;
                }
            }
            In::F => {
                qr.push(query[i - 1]);
                tr.push(b'-');
                gaps += 1;
                i -= 1;
                if way & F_OPENED != 0 {
                    state = In::H;
                }
            }
        }
    }
    qr.reverse();
    tr.reverse();
    Some(Alignment {
        score: best.score,
        query_start: i as u32 + 1,
        query_end: best.query_end,
        target_start: j as u32 + 1,
        target_end: best.target_end,
        query_row: String::from_utf8_lossy(&qr).into_owned(),
        target_row: String::from_utf8_lossy(&tr).into_owned(),
        identities,
        positives,
        gaps,
    })
}

/// One record of a FASTA file: its header (after `>`, trimmed) and its letters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    pub sequence: Vec<u8>,
}

/// Longest header kept, in bytes.
pub const NAME_MAX: usize = 200;

/// Reads FASTA: `>header` lines start records, the lines after them are its letters
/// (whitespace dropped); blank lines and `;` comments are skipped. Every record needs
/// at least one letter.
pub fn parse_fasta(text: &[u8]) -> Result<Vec<Record>, String> {
    let mut records: Vec<Record> = Vec::new();
    for (n, line) in text.split(|&b| b == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.iter().all(u8::is_ascii_whitespace) || line.first() == Some(&b';') {
            continue;
        }
        if let Some(header) = line.strip_prefix(b">") {
            let header = String::from_utf8_lossy(header);
            let mut name = header.trim().to_owned();
            if name.len() > NAME_MAX {
                let mut cut = NAME_MAX;
                while !name.is_char_boundary(cut) {
                    cut -= 1;
                }
                name.truncate(cut);
            }
            records.push(Record {
                name,
                sequence: Vec::new(),
            });
        } else {
            let record = records
                .last_mut()
                .ok_or_else(|| format!("line {}: letters before the first '>' header", n + 1))?;
            if let Some(bad) = line
                .iter()
                .find(|b| !b.is_ascii_graphic() && !b.is_ascii_whitespace())
            {
                return Err(format!("line {}: byte {bad:#04x} is not a letter", n + 1));
            }
            record
                .sequence
                .extend(line.iter().filter(|b| !b.is_ascii_whitespace()));
        }
    }
    if let Some(empty) = records.iter().find(|r| r.sequence.is_empty()) {
        return Err(format!("the sequence {:?} has no letters", empty.name));
    }
    Ok(records)
}

/// A hit of one unit: a database sequence (its index in the database), the best local
/// score with the query, and where that alignment ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub target: u32,
    pub score: i32,
    pub query_end: u32,
    pub target_end: u32,
}

/// The order hits are kept and reported in: higher score first, then lower index.
pub fn hit_order(a: &Hit, b: &Hit) -> std::cmp::Ordering {
    b.score.cmp(&a.score).then(a.target.cmp(&b.target))
}

/// One unit: the query (letter codes) against database sequences `first..` (letter
/// codes, in order), keeping the best `top` hits that score above 0, in [`hit_order`].
pub fn search(
    alphabet: Alphabet,
    query: &[u8],
    first: u32,
    targets: &[&[u8]],
    top: usize,
) -> Vec<Hit> {
    let mut scratch = Scratch::default();
    select(
        targets.iter().enumerate().map(|(k, target)| {
            let best = align(alphabet, query, target, &mut scratch);
            Hit {
                target: first + k as u32,
                score: best.score,
                query_end: best.query_end,
                target_end: best.target_end,
            }
        }),
        top,
    )
}

/// The best `top` of `hits` that score above 0, in [`hit_order`]: how every engine (the
/// CPU's [`search`], the GPU kernel) turns its per-sequence bests into a unit's hits.
pub fn select(hits: impl IntoIterator<Item = Hit>, top: usize) -> Vec<Hit> {
    let mut kept: Vec<Hit> = Vec::with_capacity(top + 1);
    for hit in hits {
        if hit.score <= 0 {
            continue;
        }
        // Kept sorted; a full list takes a new hit only if it beats the last.
        if kept.len() == top
            && kept
                .last()
                .is_some_and(|last| hit_order(&hit, last).is_ge())
        {
            continue;
        }
        let at = kept.partition_point(|h| hit_order(h, &hit).is_lt());
        kept.insert(at, hit);
        kept.truncate(top);
    }
    kept
}

/// Letter codes four to a little-endian word, as the GPU kernel reads them.
pub fn pack(codes: &[u8]) -> Vec<u32> {
    codes
        .chunks(4)
        .map(|c| {
            c.iter()
                .enumerate()
                .fold(0u32, |w, (k, &b)| w | (u32::from(b) << (8 * k)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Vectors {
        scoring: serde_json::Value,
        cases: Vec<Case>,
    }

    #[derive(serde::Deserialize)]
    struct Case {
        alphabet: String,
        note: String,
        query: String,
        target: String,
        score: i32,
        query_end: Option<u32>,
        target_end: Option<u32>,
    }

    fn vectors() -> Vectors {
        serde_json::from_str(include_str!("../../../templates/sw/vectors.json")).unwrap()
    }

    #[test]
    fn blosum62_is_the_one_the_vectors_were_made_with() {
        let v = vectors();
        let b = &v.scoring["blosum62"];
        assert_eq!(b["letters"], std::str::from_utf8(PROTEIN_LETTERS).unwrap());
        let rows: Vec<Vec<i8>> = serde_json::from_value(b["rows"].clone()).unwrap();
        assert_eq!(
            rows,
            BLOSUM62.iter().map(|r| r.to_vec()).collect::<Vec<_>>()
        );
        assert_eq!(v.scoring["dna"]["gap_open"], Alphabet::Dna.gap_open());
        assert_eq!(
            v.scoring["protein"]["gap_extend"],
            Alphabet::Protein.gap_extend()
        );
    }

    /// Every known answer from Biopython (spec 0024, criterion 1).
    #[test]
    fn matches_the_independent_implementation() {
        let mut scratch = Scratch::default();
        for c in vectors().cases {
            let a = Alphabet::parse(&c.alphabet).unwrap();
            let (q, t) = (a.encode(c.query.as_bytes()), a.encode(c.target.as_bytes()));
            let best = align(a, &q, &t, &mut scratch);
            assert_eq!(
                best.score, c.score,
                "{}: {} / {}",
                c.note, c.query, c.target
            );
            if let (Some(qe), Some(te)) = (c.query_end, c.target_end) {
                assert_eq!(
                    (best.query_end, best.target_end),
                    (qe, te),
                    "{}: ends of {} / {}",
                    c.note,
                    c.query,
                    c.target
                );
            }
        }
    }

    /// The traceback finds an alignment of the same score and end, and its rows add up
    /// to that score.
    #[test]
    fn the_traceback_explains_the_score() {
        let mut scratch = Scratch::default();
        for c in vectors().cases {
            let a = Alphabet::parse(&c.alphabet).unwrap();
            let al = traceback(a, c.query.as_bytes(), c.target.as_bytes()).unwrap();
            let (q, t) = (a.encode(c.query.as_bytes()), a.encode(c.target.as_bytes()));
            let best = align(a, &q, &t, &mut scratch);
            assert_eq!(al.score, best.score, "{}", c.note);
            assert_eq!(
                (al.query_end, al.target_end),
                (best.query_end, best.target_end)
            );
            assert_eq!(al.query_row.len(), al.target_row.len());
            // Re-score the rows: substitutions, and each gap run as open + k · extend.
            let mut score = 0;
            let (qr, tr) = (al.query_row.as_bytes(), al.target_row.as_bytes());
            let mut k = 0;
            while k < qr.len() {
                if qr[k] == b'-' || tr[k] == b'-' {
                    let in_query = qr[k] == b'-';
                    let mut len = 0;
                    while k < qr.len()
                        && (qr[k] == b'-') == in_query
                        && (qr[k] == b'-' || tr[k] == b'-')
                    {
                        len += 1;
                        k += 1;
                    }
                    score -= a.gap_open() + len * a.gap_extend();
                } else {
                    score += a.substitution(a.encode(&[qr[k]])[0], a.encode(&[tr[k]])[0]);
                    k += 1;
                }
            }
            assert_eq!(
                score, best.score,
                "{}: rows {} / {}",
                c.note, al.query_row, al.target_row
            );
            // The rows are the sequences' letters between start and end.
            let strip = |row: &str| row.replace('-', "");
            if best.score > 0 {
                assert_eq!(
                    strip(&al.query_row),
                    c.query[al.query_start as usize - 1..al.query_end as usize]
                );
                assert_eq!(
                    strip(&al.target_row),
                    c.target[al.target_start as usize - 1..al.target_end as usize]
                );
            }
        }
    }

    #[test]
    fn reads_fasta() {
        let text = b";comment\n>sp|P69905|HBA_HUMAN Hemoglobin alpha\nMVLSPADKTN\nVKAAW\r\n\n>second\nACGT ACGT\n";
        let r = parse_fasta(text).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].name, "sp|P69905|HBA_HUMAN Hemoglobin alpha");
        assert_eq!(r[0].sequence, b"MVLSPADKTNVKAAW");
        assert_eq!(r[1].sequence, b"ACGTACGT");
        assert!(parse_fasta(b"ACGT\n>x\nA").is_err());
        assert!(parse_fasta(b">x\n>y\nA").is_err());
        assert!(parse_fasta(b">x\nA\x00C").is_err());
        assert_eq!(parse_fasta(b"").unwrap(), vec![]);
        let long = format!(">{}\nA", "n".repeat(300));
        assert_eq!(
            parse_fasta(long.as_bytes()).unwrap()[0].name.len(),
            NAME_MAX
        );
    }

    /// The unit's hits are the best `top` of all pairs, in order, whatever the order
    /// the sequences come in.
    #[test]
    fn search_keeps_the_best_in_order() {
        let a = Alphabet::Dna;
        let q = a.encode(b"ACGTACGTAC");
        let db: Vec<Vec<u8>> = [
            &b"TTTT"[..],
            b"ACGTACGTAC",
            b"ACGTAC",
            b"GGGGGGGG",
            b"ACGTACGTAC",
            b"CGTA",
        ]
        .iter()
        .map(|t| a.encode(t))
        .collect();
        let refs: Vec<&[u8]> = db.iter().map(Vec::as_slice).collect();
        let hits = search(a, &q, 10, &refs, 3);
        assert_eq!(
            hits.iter().map(|h| h.target).collect::<Vec<_>>(),
            vec![11, 14, 12]
        );
        assert_eq!(hits[0].score, 20);
        // Every pair, brute force: the same.
        let mut all: Vec<Hit> = (0..db.len())
            .map(|k| {
                let b = align(a, &q, &db[k], &mut Scratch::default());
                Hit {
                    target: 10 + k as u32,
                    score: b.score,
                    query_end: b.query_end,
                    target_end: b.target_end,
                }
            })
            .filter(|h| h.score > 0)
            .collect();
        all.sort_by(hit_order);
        all.truncate(3);
        assert_eq!(hits, all);
        assert!(search(a, &q, 0, &refs, 0).is_empty());
    }

    /// Cells per second on this machine, one core (spec 0024, criterion 5):
    /// `cargo test --release -p kernels sw::tests::speed -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn speed() {
        let mut state = 7u32;
        let mut letters = |n: usize, alphabet: &[u8]| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    alphabet[state as usize % alphabet.len()]
                })
                .collect()
        };
        for (a, abc) in [
            (Alphabet::Protein, &PROTEIN_LETTERS[..20]),
            (Alphabet::Dna, &b"ACGT"[..]),
        ] {
            let q = a.encode(&letters(500, abc));
            let targets: Vec<Vec<u8>> = (0..400).map(|_| a.encode(&letters(1000, abc))).collect();
            let mut scratch = Scratch::default();
            let started = std::time::Instant::now();
            let mut sum = 0i64;
            for t in &targets {
                sum += i64::from(align(a, &q, t, &mut scratch).score);
            }
            let s = started.elapsed().as_secs_f64();
            let cells = 500.0 * 1000.0 * 400.0;
            println!("{a:?}: {:.0} M cells/s ({sum})", cells / s / 1e6);
        }
    }
}
