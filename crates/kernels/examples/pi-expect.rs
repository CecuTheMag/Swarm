//! The exact result of a π job, for scripts that check one (spec 0026's soak test):
//!
//!     cargo run --release -p kernels --example pi-expect -- UNITS SAMPLES_PER_UNIT SEED
//!
//! prints `{"inside": …, "total": …}`, the parts of the job's result that must match.

fn main() {
    let arg = |i: usize| -> u32 {
        std::env::args()
            .nth(i)
            .expect("UNITS SAMPLES_PER_UNIT SEED")
            .parse()
            .expect("a number")
    };
    let (units, samples, seed) = (arg(1), arg(2), arg(3));
    let inside: u64 = (0..units)
        .map(|unit_index| {
            u64::from(kernels::pi::count_inside(kernels::pi::UnitParams {
                seed,
                unit_index,
                samples,
            }))
        })
        .sum();
    let total = u64::from(units) * u64::from(samples);
    println!(
        "{}",
        serde_json::json!({ "inside": inside, "total": total })
    );
}
