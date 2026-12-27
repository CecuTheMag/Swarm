//! Searches for a timetable of the school on standard input, as many devices would.
//!
//! `cargo run --release -p timetable --example solve-school -- ITERATIONS SEARCHES [HISTORY] <
//! school.json` prints the best timetable's cost and slots as JSON. `scripts/published-timetables.py`
//! uses it to measure the search on published problems (spec 0062).

use std::sync::atomic::{AtomicU32, Ordering};
use timetable::{Problem, School, Search, cost, solve};

fn main() {
    let args: Vec<u32> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("numbers"))
        .collect();
    let (iterations, searches, history) = match args[..] {
        [i, s] => (i, s, None),
        [i, s, h] => (i, s, Some(h)),
        _ => panic!("ITERATIONS SEARCHES [HISTORY]"),
    };
    let school: School = serde_json::from_reader(std::io::stdin()).expect("a school");
    let p = Problem::new(&school).expect("a valid school");
    let next = AtomicU32::new(0);
    // Half the cores: a measurement should not take the whole computer.
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().div_ceil(2));
    let mut found: Vec<(u64, u32, Vec<u16>)> = std::thread::scope(|s| {
        let running: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= searches {
                            return mine;
                        }
                        let mut search = Search::unit(2026, i, iterations);
                        search.history = history.unwrap_or(search.history);
                        let slots = solve(&p, search);
                        mine.push((cost(&p, &slots).expect("a timetable").total, i, slots));
                    }
                })
            })
            .collect();
        running
            .into_iter()
            .flat_map(|t| t.join().expect("a search"))
            .collect()
    });
    // The earlier search wins a tie, however the threads ran.
    found.sort();
    let (total, search, slots) = &found[0];
    let c = cost(&p, slots).expect("a timetable");
    println!(
        "{}",
        serde_json::json!({
            "total": total, "hard": c.hard, "search": search,
            "breakdown": c.breakdown, "slots": slots,
        })
    );
}
