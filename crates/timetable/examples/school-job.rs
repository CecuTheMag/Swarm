//! Prints a timetable job for the example school, for scripts (spec 0026's soak test):
//!
//!     cargo run --release -p timetable --example school-job -- CLASSES SEARCHES ITERATIONS
//!
//! The school is `timetable::sample::school` with CLASSES classes and seed 1.

fn main() {
    let arg = |i: usize, default: u64| {
        std::env::args()
            .nth(i)
            .map_or(default, |a| a.parse().expect("a number"))
    };
    let school = timetable::sample::school(1, arg(1, 40) as usize);
    let job = serde_json::json!({
        "template": "tt",
        "params": {
            "school": school,
            "searches": arg(2, 8),
            "iterations": arg(3, 2_000_000),
            "seed": 1,
        },
    });
    println!("{job}");
}
