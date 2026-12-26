//! Sequence alignment (spec 0024): one unit is one query against a range of database
//! sequences. The coordinator re-scores the best hit of every result, and keeps the
//! database (a blob of up to 16 MB) out of the job's stored parameters.

use super::Template;
use kernels::sw::{self as kernel, Alphabet, Record};
use protocol::templates::sw::{
    Alignment, Hit, ID, JobParams, JobResult, MAX_DATABASE_BYTES, MAX_QUERIES, MAX_QUERY_LETTERS,
    MAX_SEQUENCE_LETTERS, MAX_SEQUENCES, MAX_TOP, QueryResult, ResultHit, StoredParams, UNIT_CELLS,
    UnitOutput, UnitParams, VERSION,
};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::sync::{Arc, LazyLock, Mutex};

pub struct Sw;

fn parse<T: serde::de::DeserializeOwned>(v: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| format!("invalid {what}: {e}"))
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).expect("plain structs always serialize")
}

fn alphabet(name: &str) -> Result<Alphabet, String> {
    Alphabet::parse(name).ok_or_else(|| format!("alphabet must be dna or protein, not {name:?}"))
}

/// A database as the coordinator keeps it in memory: its records, by hash.
pub struct Database {
    pub records: Vec<Record>,
}

/// Databases by their hash.
type Kept = Vec<(String, Arc<Database>)>;

/// The databases of recent jobs, newest last; a few, since each may be 16 MB.
static DATABASES: LazyLock<Mutex<Kept>> = LazyLock::new(|| Mutex::new(Vec::new()));
const DATABASES_KEPT: usize = 4;

fn cached(sha256: &str) -> Option<Arc<Database>> {
    let kept = DATABASES.lock().ok()?;
    kept.iter()
        .find(|(h, _)| h == sha256)
        .map(|(_, db)| db.clone())
}

fn keep(sha256: String, db: Arc<Database>) {
    if let Ok(mut kept) = DATABASES.lock() {
        kept.retain(|(h, _)| *h != sha256);
        kept.push((sha256, db));
        let excess = kept.len().saturating_sub(DATABASES_KEPT);
        kept.drain(..excess);
    }
}

/// Reads and checks a database against the limits.
pub fn read_database(text: &[u8]) -> Result<Database, String> {
    if text.len() > MAX_DATABASE_BYTES {
        return Err(format!(
            "the database is {} bytes; at most {MAX_DATABASE_BYTES}",
            text.len()
        ));
    }
    let records = kernel::parse_fasta(text).map_err(|e| format!("database: {e}"))?;
    if records.is_empty() {
        return Err("the database has no sequences".into());
    }
    if records.len() > MAX_SEQUENCES {
        return Err(format!(
            "the database has {} sequences; at most {MAX_SEQUENCES}",
            records.len()
        ));
    }
    if let Some(r) = records
        .iter()
        .find(|r| r.sequence.len() > MAX_SEQUENCE_LETTERS)
    {
        return Err(format!(
            "the sequence {:?} has {} letters; at most {MAX_SEQUENCE_LETTERS}",
            r.name,
            r.sequence.len()
        ));
    }
    Ok(Database { records })
}

/// The database of a job, from memory or from its bytes.
pub fn database(sha256: &str, bytes: &[u8]) -> Result<Arc<Database>, String> {
    if let Some(db) = cached(sha256) {
        return Ok(db);
    }
    if hex::encode(Sha256::digest(bytes)) != sha256 {
        return Err("the stored database does not match its hash".into());
    }
    let db = Arc::new(read_database(bytes)?);
    keep(sha256.to_owned(), db.clone());
    Ok(db)
}

/// The units of a job, as (query, first, last): each query against consecutive
/// sequences until about [`UNIT_CELLS`] cells. Deterministic, so the result can name
/// the units again from the stored parameters and the database.
pub fn plan(query_lengths: &[usize], sequence_lengths: &[usize]) -> Vec<(u32, u32, u32)> {
    let mut units = Vec::new();
    for (q, &qlen) in query_lengths.iter().enumerate() {
        let budget = UNIT_CELLS / qlen.max(1) as u64;
        let mut first = 0usize;
        let mut letters = 0u64;
        for (k, &len) in sequence_lengths.iter().enumerate() {
            if letters > 0 && letters + len as u64 > budget {
                units.push((q as u32, first as u32, k as u32));
                first = k;
                letters = 0;
            }
            letters += len as u64;
        }
        units.push((q as u32, first as u32, sequence_lengths.len() as u32));
    }
    units
}

fn check_queries(p: &JobParams) -> Result<Alphabet, String> {
    let a = alphabet(&p.alphabet)?;
    if p.queries.is_empty() || p.queries.len() > MAX_QUERIES {
        return Err(format!("between 1 and {MAX_QUERIES} queries"));
    }
    for q in &p.queries {
        let n = q.sequence.len();
        if n == 0 || n > MAX_QUERY_LETTERS {
            return Err(format!(
                "the query {:?} has {n} letters; 1 to {MAX_QUERY_LETTERS}",
                q.name
            ));
        }
        if !q
            .sequence
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b == b'*')
        {
            return Err(format!(
                "the query {:?} has characters that are not letters",
                q.name
            ));
        }
        if q.name.len() > kernel::NAME_MAX {
            return Err(format!(
                "query names are at most {} bytes",
                kernel::NAME_MAX
            ));
        }
    }
    if p.top == 0 || p.top > MAX_TOP {
        return Err(format!("top must be 1 to {MAX_TOP}"));
    }
    Ok(a)
}

impl Template for Sw {
    fn id(&self) -> &'static str {
        ID
    }

    fn version(&self) -> u32 {
        VERSION
    }

    /// The kernel is Rust (native and WebAssembly), so the pin is its behaviour: the
    /// known answers from Biopython it must reproduce.
    fn kernel_source(&self) -> Option<&'static str> {
        Some(include_str!("../../../../templates/sw/vectors.json"))
    }

    fn split(&self, params: &Value) -> Result<Vec<Value>, String> {
        let p: JobParams = parse(params, "params")?;
        check_queries(&p)?;
        let bytes = p.database.as_bytes();
        let sha256 = hex::encode(Sha256::digest(bytes));
        let db = Arc::new(read_database(bytes)?);
        keep(sha256.clone(), db.clone());
        let queries: Vec<usize> = p.queries.iter().map(|q| q.sequence.len()).collect();
        let sequences: Vec<usize> = db.records.iter().map(|r| r.sequence.len()).collect();
        Ok(plan(&queries, &sequences)
            .into_iter()
            .map(|(query, first, last)| {
                to_value(&UnitParams {
                    alphabet: p.alphabet.clone(),
                    database: sha256.clone(),
                    query,
                    sequence: p.queries[query as usize].sequence.clone(),
                    first,
                    last,
                    top: p.top,
                })
            })
            .collect())
    }

    fn blob(&self, params: &Value) -> Option<Vec<u8>> {
        let p: JobParams = parse(params, "params").ok()?;
        Some(p.database.into_bytes())
    }

    fn blob_field(&self) -> Option<&'static str> {
        Some("database")
    }

    fn stored_params(&self, params: &Value) -> Value {
        let Ok(p) = parse::<JobParams>(params, "params") else {
            return params.clone();
        };
        let sha256 = hex::encode(Sha256::digest(p.database.as_bytes()));
        let (sequences, letters) = cached(&sha256).map_or((0, 0), |db| {
            (
                db.records.len() as u32,
                db.records.iter().map(|r| r.sequence.len() as u64).sum(),
            )
        });
        to_value(&StoredParams {
            alphabet: p.alphabet,
            queries: p.queries,
            database: sha256,
            sequences,
            letters,
            top: p.top,
        })
    }

    fn needs_blob(&self, job_params: &Value) -> Option<String> {
        let p: StoredParams = parse(job_params, "params").ok()?;
        cached(&p.database).is_none().then_some(p.database)
    }

    fn load_blob(&self, sha256: &str, bytes: &[u8]) -> Result<(), String> {
        database(sha256, bytes).map(|_| ())
    }

    fn validate_output(&self, unit_params: &Value, output: &Value) -> Result<(), String> {
        let u: UnitParams = parse(unit_params, "unit params")?;
        let o: UnitOutput = parse(output, "output")?;
        if o.hits.len() > u.top as usize {
            return Err(format!("{} hits; at most {}", o.hits.len(), u.top));
        }
        let query_letters = u.sequence.len() as u32;
        for h in &o.hits {
            if !(u.first..u.last).contains(&h.target) {
                return Err(format!(
                    "hit {} is outside {}..{}",
                    h.target, u.first, u.last
                ));
            }
            if h.score == 0 || h.query_end == 0 || h.query_end > query_letters || h.target_end == 0
            {
                return Err("a hit with no score or an end outside the query".into());
            }
        }
        let ordered = o.hits.windows(2).all(|w| {
            w[0].score > w[1].score || (w[0].score == w[1].score && w[0].target < w[1].target)
        });
        if !ordered {
            return Err("hits are not in order (score, then sequence)".into());
        }
        Ok(())
    }

    /// The form, every hit's end inside its sequence, and the best hit re-scored here: a
    /// device cannot claim a better alignment than the data allow.
    fn check_output(
        &self,
        job_params: &Value,
        unit_params: &Value,
        output: &Value,
    ) -> Result<(), String> {
        self.validate_output(unit_params, output)?;
        let p: StoredParams = parse(job_params, "params")?;
        let u: UnitParams = parse(unit_params, "unit params")?;
        let o: UnitOutput = parse(output, "output")?;
        let Some(db) = cached(&p.database) else {
            // `needs_blob` loads it before every check; only an eviction racing this
            // check gets here, and an honest result must not pay for it.
            tracing::warn!("sequence database not in memory: best hit not re-scored");
            return Ok(());
        };
        for h in &o.hits {
            let len = db
                .records
                .get(h.target as usize)
                .map_or(0, |r| r.sequence.len() as u32);
            if h.target_end > len {
                return Err(format!("hit {} ends past its sequence", h.target));
            }
        }
        if let Some(best) = o.hits.first() {
            let a = alphabet(&u.alphabet)?;
            let query = a.encode(u.sequence.as_bytes());
            let target = a.encode(&db.records[best.target as usize].sequence);
            let found = kernel::align(a, &query, &target, &mut kernel::Scratch::default());
            let claimed = (best.score, best.query_end, best.target_end);
            let actual = (found.score as u32, found.query_end, found.target_end);
            if claimed != actual {
                return Err(format!(
                    "the best hit claims {claimed:?}; the data give {actual:?}"
                ));
            }
        }
        Ok(())
    }

    fn agree(&self, _unit_params: &Value, a: &Value, b: &Value) -> bool {
        matches!(
            (parse::<UnitOutput>(a, "output"), parse::<UnitOutput>(b, "output")),
            (Ok(a), Ok(b)) if a == b
        )
    }

    /// Each query's best hits over all its units, with the sequences' names.
    fn aggregate(&self, job_params: &Value, outputs: &[Value]) -> Result<Value, String> {
        let p: StoredParams = parse(job_params, "params")?;
        let db = cached(&p.database).ok_or("the sequence database is not in memory")?;
        let queries: Vec<usize> = p.queries.iter().map(|q| q.sequence.len()).collect();
        let sequences: Vec<usize> = db.records.iter().map(|r| r.sequence.len()).collect();
        let units = plan(&queries, &sequences);
        if units.len() != outputs.len() {
            return Err(format!(
                "{} results for {} units",
                outputs.len(),
                units.len()
            ));
        }
        let mut per_query: Vec<Vec<Hit>> = vec![Vec::new(); p.queries.len()];
        for ((query, _, _), output) in units.iter().zip(outputs) {
            let o: UnitOutput = parse(output, "output")?;
            per_query[*query as usize].extend(o.hits);
        }
        let queries = p
            .queries
            .iter()
            .zip(per_query)
            .map(|(q, mut hits)| {
                hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.target.cmp(&b.target)));
                hits.truncate(p.top as usize);
                QueryResult {
                    name: q.name.clone(),
                    length: q.sequence.len() as u32,
                    hits: hits
                        .into_iter()
                        .map(|h| {
                            let r = &db.records[h.target as usize];
                            ResultHit {
                                target: h.target,
                                name: r.name.clone(),
                                length: r.sequence.len() as u32,
                                score: h.score,
                                query_end: h.query_end,
                                target_end: h.target_end,
                            }
                        })
                        .collect(),
                }
            })
            .collect();
        Ok(to_value(&JobResult { queries }))
    }
}

/// One hit's alignment (spec 0024): the query against the hit's database sequence, by
/// traceback when the pair is small enough, otherwise the score and the ends alone.
pub fn alignment(
    p: &StoredParams,
    db: &Database,
    query: usize,
    target: usize,
) -> Result<Alignment, String> {
    let a = alphabet(&p.alphabet)?;
    let q = p.queries.get(query).ok_or("no such query")?;
    let t = db.records.get(target).ok_or("no such sequence")?;
    let (qs, ts) = (q.sequence.as_bytes(), t.sequence.as_slice());
    let found = kernel::traceback(a, qs, ts);
    let best = found.as_ref().map_or_else(
        || {
            let b = kernel::align(
                a,
                &a.encode(qs),
                &a.encode(ts),
                &mut kernel::Scratch::default(),
            );
            (b.score, b.query_end, b.target_end)
        },
        |al| (al.score, al.query_end, al.target_end),
    );
    let mut view = Alignment {
        query: q.name.clone(),
        target: t.name.clone(),
        score: best.0.max(0) as u32,
        query_start: 0,
        query_end: best.1,
        target_start: 0,
        target_end: best.2,
        query_row: String::new(),
        target_row: String::new(),
        middle: String::new(),
        identities: 0,
        positives: 0,
        gaps: 0,
        columns: 0,
    };
    if let Some(al) = found {
        let middle = al
            .query_row
            .bytes()
            .zip(al.target_row.bytes())
            .map(|(x, y)| {
                if x == b'-' || y == b'-' {
                    ' '
                } else {
                    let (cx, cy) = (a.encode(&[x])[0], a.encode(&[y])[0]);
                    if cx == cy && a.substitution(cx, cy) > 0 {
                        '|'
                    } else if a.substitution(cx, cy) > 0 {
                        '+'
                    } else {
                        ' '
                    }
                }
            })
            .collect();
        view.query_start = al.query_start;
        view.target_start = al.target_start;
        view.columns = al.query_row.len() as u32;
        view.query_row = al.query_row;
        view.target_row = al.target_row;
        view.middle = middle;
        view.identities = al.identities;
        view.positives = al.positives;
        view.gaps = al.gaps;
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fasta(seqs: &[(&str, &str)]) -> String {
        seqs.iter().map(|(n, s)| format!(">{n}\n{s}\n")).collect()
    }

    fn job(db: &str, queries: &[&str], top: u32) -> Value {
        json!({
            "alphabet": "dna",
            "queries": queries.iter().enumerate()
                .map(|(i, s)| json!({"name": format!("q{i}"), "sequence": s}))
                .collect::<Vec<_>>(),
            "database": db,
            "top": top,
        })
    }

    /// What an honest device returns.
    fn honest(unit: &Value) -> Value {
        let u: UnitParams = serde_json::from_value(unit.clone()).unwrap();
        let db = cached(&u.database).unwrap();
        let a = Alphabet::parse(&u.alphabet).unwrap();
        let q = a.encode(u.sequence.as_bytes());
        let targets: Vec<Vec<u8>> = db.records[u.first as usize..u.last as usize]
            .iter()
            .map(|r| a.encode(&r.sequence))
            .collect();
        let refs: Vec<&[u8]> = targets.iter().map(Vec::as_slice).collect();
        let hits = kernel::search(a, &q, u.first, &refs, u.top as usize);
        to_value(&UnitOutput {
            hits: hits
                .into_iter()
                .map(|h| Hit {
                    target: h.target,
                    score: h.score as u32,
                    query_end: h.query_end,
                    target_end: h.target_end,
                })
                .collect(),
        })
    }

    fn random_dna(seed: &mut u32, n: usize) -> String {
        (0..n)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                b"ACGT"[*seed as usize % 4] as char
            })
            .collect()
    }

    #[test]
    fn the_plan_covers_every_pair_once() {
        let queries = [10_000, 1, 500];
        let sequences: Vec<usize> = (0..1000).map(|k| 1 + (k * 7919) % 90_000).collect();
        let units = plan(&queries, &sequences);
        for (q, &qlen) in queries.iter().enumerate() {
            let mine: Vec<_> = units.iter().filter(|u| u.0 == q as u32).collect();
            assert_eq!(mine.first().unwrap().1, 0);
            assert_eq!(mine.last().unwrap().2, sequences.len() as u32);
            for w in mine.windows(2) {
                assert_eq!(w[0].2, w[1].1, "contiguous");
            }
            for u in &mine {
                assert!(u.1 < u.2, "never empty");
                let letters: u64 = sequences[u.1 as usize..u.2 as usize]
                    .iter()
                    .map(|&l| l as u64)
                    .sum();
                // Within budget, unless one sequence alone is larger.
                assert!(letters * qlen as u64 <= UNIT_CELLS || u.2 - u.1 == 1);
            }
        }
    }

    /// A whole job through split, honest results, checks and aggregation equals a
    /// brute-force search over every pair (spec 0024, criterion 3).
    #[test]
    fn a_job_finds_what_brute_force_finds() {
        let mut seed = 99;
        let core = random_dna(&mut seed, 300);
        let mut seqs: Vec<(String, String)> = (0..400)
            .map(|k| {
                (
                    format!("s{k} random"),
                    random_dna(&mut seed, 50 + (k * 37) % 4000),
                )
            })
            .collect();
        // A few related sequences, so the best hits mean something.
        for k in [17usize, 250, 399] {
            seqs[k].1 = format!(
                "{}{}{}",
                random_dna(&mut seed, 40),
                &core[20..280],
                random_dna(&mut seed, 40)
            );
        }
        let db = fasta(
            &seqs
                .iter()
                .map(|(n, s)| (n.as_str(), s.as_str()))
                .collect::<Vec<_>>(),
        );
        let q2 = random_dna(&mut seed, 2000);
        let params = job(&db, &[&core, &q2], 5);
        let units = Sw.split(&params).unwrap();
        assert!(units.len() > 2, "{} units", units.len());
        let stored = Sw.stored_params(&params);
        assert!(stored.get("database").unwrap().as_str().unwrap().len() == 64);
        assert_eq!(stored["sequences"], 400);
        assert!(
            stored.to_string().len() < 10_000,
            "the stored params stay small"
        );
        let outputs: Vec<Value> = units.iter().map(honest).collect();
        for (u, o) in units.iter().zip(&outputs) {
            Sw.check_output(&stored, u, o).unwrap();
            assert!(Sw.agree(u, o, &honest(u)));
        }
        let result: JobResult =
            serde_json::from_value(Sw.aggregate(&stored, &outputs).unwrap()).unwrap();
        // Brute force.
        let a = Alphabet::Dna;
        for (qi, q) in [&core, &q2].iter().enumerate() {
            let qc = a.encode(q.as_bytes());
            let mut all: Vec<kernel::Hit> = seqs
                .iter()
                .enumerate()
                .map(|(k, (_, s))| {
                    let b = kernel::align(
                        a,
                        &qc,
                        &a.encode(s.as_bytes()),
                        &mut kernel::Scratch::default(),
                    );
                    kernel::Hit {
                        target: k as u32,
                        score: b.score,
                        query_end: b.query_end,
                        target_end: b.target_end,
                    }
                })
                .filter(|h| h.score > 0)
                .collect();
            all.sort_by(kernel::hit_order);
            all.truncate(5);
            let got: Vec<(u32, u32)> = result.queries[qi]
                .hits
                .iter()
                .map(|h| (h.target, h.score))
                .collect();
            let want: Vec<(u32, u32)> = all.iter().map(|h| (h.target, h.score as u32)).collect();
            assert_eq!(got, want, "query {qi}");
        }
        let best = &result.queries[0].hits;
        assert_eq!(
            best.iter().take(3).map(|h| h.target).collect::<Vec<_>>(),
            vec![17, 250, 399]
        );
        assert_eq!(best[0].name, "s17 random");
        // The alignment of the best hit, on request.
        let sp: StoredParams = serde_json::from_value(stored.clone()).unwrap();
        let db = cached(&sp.database).unwrap();
        let al = alignment(&sp, &db, 0, 17).unwrap();
        assert_eq!(al.score, best[0].score);
        // The shared 260 letters, and perhaps a flank letter that matches by chance.
        assert!(al.query_start <= 21 && al.query_end >= 280, "{al:?}");
        assert!(al.identities >= 260);
        assert_eq!(al.middle.len(), al.query_row.len());
        assert!(al.middle.contains(&"|".repeat(260)));
    }

    #[test]
    fn a_better_claim_or_a_wrong_form_is_refused() {
        let db = fasta(&[("a", "ACGTACGTACGT"), ("b", "TTTTTTTT"), ("c", "ACGTAC")]);
        let params = job(&db, &["ACGTACGTACGT"], 3);
        let units = Sw.split(&params).unwrap();
        let stored = Sw.stored_params(&params);
        let good = honest(&units[0]);
        Sw.check_output(&stored, &units[0], &good).unwrap();
        let mut better = good.clone();
        better["hits"][0]["score"] = json!(good["hits"][0]["score"].as_u64().unwrap() + 2);
        assert!(
            Sw.check_output(&stored, &units[0], &better)
                .unwrap_err()
                .contains("claims")
        );
        let mut outside = good.clone();
        outside["hits"][0]["target"] = json!(7);
        assert!(Sw.check_output(&stored, &units[0], &outside).is_err());
        let mut unordered = good.clone();
        unordered["hits"] = json!([good["hits"][1], good["hits"][0]]);
        assert!(Sw.check_output(&stored, &units[0], &unordered).is_err());
        let mut past_end = good.clone();
        past_end["hits"][1]["target_end"] = json!(500);
        assert!(Sw.check_output(&stored, &units[0], &past_end).is_err());
        // Leaving a hit out passes the checks, but not agreement with an honest device.
        let mut fewer = good.clone();
        fewer["hits"].as_array_mut().unwrap().pop();
        Sw.check_output(&stored, &units[0], &fewer).unwrap();
        assert!(!Sw.agree(&units[0], &good, &fewer));
    }

    #[test]
    fn limits() {
        let db = fasta(&[("a", "ACGT")]);
        assert!(Sw.split(&job(&db, &[], 3)).is_err());
        assert!(Sw.split(&job(&db, &["ACGT"], 0)).is_err());
        assert!(Sw.split(&job(&db, &["ACGT"], 51)).is_err());
        assert!(Sw.split(&job(&db, &["AC GT"], 3)).is_err());
        assert!(Sw.split(&job(&db, &[&"A".repeat(10_001)], 3)).is_err());
        assert!(Sw.split(&job("", &["ACGT"], 3)).is_err());
        assert!(Sw.split(&job(">x\n", &["ACGT"], 3)).is_err());
        let mut p = job(&db, &["ACGT"], 3);
        p["alphabet"] = json!("rna");
        assert!(Sw.split(&p).is_err());
        assert!(Sw.split(&job(&db, &["ACGT"], 3)).is_ok());
    }

    /// After a restart the database is not in memory: the coordinator asks for it.
    #[test]
    fn a_missing_database_is_asked_for() {
        let mut seed = 5;
        let db = fasta(&[("a", &random_dna(&mut seed, 64))]);
        let params = job(&db, &["ACGT"], 3);
        Sw.split(&params).unwrap();
        let stored = Sw.stored_params(&params);
        let sha = stored["database"].as_str().unwrap().to_owned();
        assert_eq!(Sw.needs_blob(&stored), None);
        DATABASES.lock().unwrap().retain(|(h, _)| *h != sha);
        assert_eq!(Sw.needs_blob(&stored), Some(sha.clone()));
        assert!(
            Sw.load_blob(&sha, b">other\nA").is_err(),
            "the hash is checked"
        );
        Sw.load_blob(&sha, db.as_bytes()).unwrap();
        assert_eq!(Sw.needs_blob(&stored), None);
    }
}
