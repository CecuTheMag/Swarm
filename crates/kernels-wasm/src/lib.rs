//! Reference kernels exported for the browser's CPU fallback.
//!
//! Built with `cargo build -p kernels-wasm --target wasm32-unknown-unknown --release`
//! (the web build does this). The module has no imports and no memory use beyond
//! the stack, so the browser instantiates it with an empty import object.
//!
//! WebAssembly has no unsigned types: `u32` arguments and results cross the
//! boundary as `i32` with the same bits, so JavaScript passes them as numbers and
//! reads results with `>>> 0`.

/// Samples `start..end` of a π unit inside the quarter circle
/// (see [`kernels::pi::count_inside_range`]).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn pi_count_inside_range(seed: u32, unit_index: u32, start: u32, end: u32) -> u32 {
    kernels::pi::count_inside_range(seed, unit_index, start, end)
}

thread_local! {
    /// Holds the last tile rendered by [`pt_render_rows`]; JavaScript reads it
    /// through the module's memory.
    static PT_OUT: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Renders rows `row_start..row_end` of a path-tracer tile (see
/// [`kernels::pt::render_rows`]) and returns a pointer to the
/// `(row_end − row_start) × w × 3` radiance sums in this module's memory. The data
/// stays valid until the next call.
#[allow(unsafe_code, clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub extern "C" fn pt_render_rows(
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    spp: u32,
    pass: u32,
    seed: u32,
    row_start: u32,
    row_end: u32,
) -> *const f32 {
    let params = kernels::pt::TileParams {
        width,
        height,
        x,
        y,
        w,
        h,
        spp,
        pass,
        seed,
    };
    PT_OUT.with_borrow_mut(|out| {
        out.clear();
        out.resize((row_end - row_start) as usize * w as usize * 3, 0.0);
        kernels::pt::render_rows(&params, row_start, row_end, out);
        out.as_ptr()
    })
}

/// A dataset, and the same images as the browser uploads them to the GPU: pixels of
/// the training then validation images, and their labels in the same order.
struct Images {
    data: kernels::nn::Dataset,
    pixels: Vec<u8>,
    labels: Vec<u8>,
}

thread_local! {
    /// Generated on first use.
    static GLYPHS: std::cell::OnceCell<Images> = const { std::cell::OnceCell::new() };
    /// `mnist`, once the page has handed over the file (see [`nn_mnist_buffer`]).
    static MNIST: std::cell::OnceCell<Images> = const { std::cell::OnceCell::new() };
    static MNIST_IN: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// Holds the last result of [`nn_init`] or [`nn_train`].
    static NN_OUT: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

impl Images {
    fn new(data: kernels::nn::Dataset) -> Self {
        let pixels = [data.train_x.as_slice(), &data.val_x].concat();
        let labels = [data.train_y.as_slice(), &data.val_y].concat();
        Images {
            data,
            pixels,
            labels,
        }
    }
}

fn with_glyphs<T>(f: impl FnOnce(&Images) -> T) -> T {
    GLYPHS.with(|cell| f(cell.get_or_init(|| Images::new(kernels::nn::glyphs::dataset()))))
}

/// A buffer of [`kernels::nn::mnist::BYTES`] bytes for the page to copy the packed
/// `mnist` file into, then call [`nn_mnist_load`]. The page checks the file's SHA-256.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_mnist_buffer() -> *mut u8 {
    MNIST_IN.with_borrow_mut(|b| {
        b.resize(kernels::nn::mnist::BYTES, 0);
        b.as_mut_ptr()
    })
}

/// Reads the file copied into [`nn_mnist_buffer`]: 1 if it is a valid `mnist`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_mnist_load() -> u32 {
    let parsed = MNIST_IN.with_borrow_mut(|b| kernels::nn::mnist::parse(&std::mem::take(b)));
    match parsed {
        Ok(data) => {
            MNIST.with(|cell| {
                let _ = cell.set(Images::new(data));
            });
            1
        }
        Err(_) => 0,
    }
}

/// The dataset `0` (`glyphs`) or `1` (`mnist`, once loaded).
fn with_dataset<T>(dataset: u32, f: impl FnOnce(&Images) -> T) -> Option<T> {
    match dataset {
        0 => Some(with_glyphs(f)),
        1 => MNIST.with(|cell| cell.get().map(f)),
        _ => None,
    }
}

/// Pixels of `glyphs` (training images, then validation images; 196 bytes each).
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_glyphs_pixels() -> *const u8 {
    with_glyphs(|g| g.pixels.as_ptr())
}

/// Labels of `glyphs`, in the order of [`nn_glyphs_pixels`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_glyphs_labels() -> *const u8 {
    with_glyphs(|g| g.labels.as_ptr())
}

fn weight_words(layers: &[kernels::nn::Layer], out: &mut Vec<u32>) {
    out.extend(
        layers
            .iter()
            .flat_map(|l| l.w.iter().chain(&l.b))
            .map(|&v| v as u32),
    );
}

/// Initial master weights of a configuration (see [`kernels::nn::init_layers`]):
/// per layer its weights, then its biases. Valid until the next call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_init(hidden: u32, layers: u32, seed: u32) -> *const u32 {
    let cfg = kernels::nn::Config {
        hidden,
        layers,
        lr_q16: 0,
        batch_log2: 0,
        steps: 1,
        seed,
    };
    NN_OUT.with_borrow_mut(|out| {
        out.clear();
        weight_words(
            &kernels::nn::init_layers(&cfg, kernels::nn::glyphs::DIM),
            out,
        );
        out.as_ptr()
    })
}

/// Trains a configuration on dataset `dataset` (see [`with_dataset`] and
/// [`kernels::nn::train`]). The result is the number of correct validation images,
/// the 16 curve points, then the final weights as for [`nn_init`]; valid until the
/// next call. Null for a dataset that is not loaded.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn nn_train(
    dataset: u32,
    hidden: u32,
    layers: u32,
    lr_q16: u32,
    batch_log2: u32,
    steps: u32,
    seed: u32,
) -> *const u32 {
    let cfg = kernels::nn::Config {
        hidden,
        layers,
        lr_q16,
        batch_log2,
        steps,
        seed,
    };
    let Some(trained) = with_dataset(dataset, |d| kernels::nn::train(&cfg, &d.data)) else {
        return std::ptr::null();
    };
    NN_OUT.with_borrow_mut(|out| {
        out.clear();
        out.push(trained.correct);
        out.extend(trained.curve);
        weight_words(&trained.layers, out);
        out.as_ptr()
    })
}

thread_local! {
    /// The school of the next timetable search, as JSON (spec 0013).
    static TT_SCHOOL: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The last search's timetable (little-endian `u16` slots) and its cost.
    static TT_SLOTS: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static TT_COST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Room for a school of `len` bytes of JSON; JavaScript writes it there before
/// [`tt_solve`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_school(len: u32) -> *mut u8 {
    TT_SCHOOL.with_borrow_mut(|school| {
        school.clear();
        school.resize(len as usize, 0);
        school.as_mut_ptr()
    })
}

/// Runs search `index` of a job with `seed` (see [`timetable::Search::unit`]) over the
/// school written at [`tt_school`]. Returns the timetable's length in bytes, read at
/// [`tt_slots`], or −1 if the school is not valid.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_solve(seed: u32, index: u32, iterations: u32) -> i32 {
    let Some(problem) = TT_SCHOOL.with_borrow(|bytes| {
        serde_json::from_slice::<timetable::School>(bytes)
            .ok()
            .and_then(|school| timetable::Problem::new(&school).ok())
    }) else {
        return -1;
    };
    let slots = timetable::solve(&problem, timetable::Search::unit(seed, index, iterations));
    let cost = timetable::cost(&problem, &slots).map_or(u64::MAX, |c| c.total);
    TT_COST.set(cost);
    TT_SLOTS.with_borrow_mut(|out| {
        out.clear();
        out.extend(slots.iter().flat_map(|s| s.to_le_bytes()));
        out.len() as i32
    })
}

/// The last search's timetable; valid until the next search.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_slots() -> *const u8 {
    TT_SLOTS.with_borrow(|out| out.as_ptr())
}

/// The last search's cost. A float, so JavaScript reads it as a number: costs stay far
/// below 2⁵³, where every integer is exact.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_cost() -> f64 {
    TT_COST.get() as f64
}

thread_local! {
    /// The school a person is editing a timetable of, checked (spec 0015).
    static TT_PROBLEM: std::cell::RefCell<Option<timetable::Problem>> = const { std::cell::RefCell::new(None) };
    /// The timetable to score, little-endian `u16` slots, and the score as JSON.
    static TT_TIMETABLE: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static TT_OUT: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Checks the school written at [`tt_school`] and keeps it for [`tt_score`]. Returns
/// its number of lesson hours, or −1 if it is not valid.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_prepare() -> i32 {
    let problem = TT_SCHOOL.with_borrow(|bytes| {
        serde_json::from_slice::<timetable::School>(bytes)
            .ok()
            .and_then(|school| timetable::Problem::new(&school).ok())
    });
    let hours = problem.as_ref().map_or(-1, |p| p.hours.len() as i32);
    TT_PROBLEM.set(problem);
    hours
}

/// Room for a timetable of `hours` slots; JavaScript writes it there before
/// [`tt_score`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_timetable(hours: u32) -> *mut u8 {
    TT_TIMETABLE.with_borrow_mut(|slots| {
        slots.clear();
        slots.resize(hours as usize * 2, 0);
        slots.as_mut_ptr()
    })
}

/// Scores the timetable written at [`tt_timetable`] for the school of [`tt_prepare`],
/// exactly as the coordinator does: writes `{"cost": …}` or `{"error": "…"}` as JSON,
/// read at [`tt_out`], and returns its length.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_score() -> i32 {
    let score = TT_PROBLEM.with_borrow(|problem| {
        let Some(problem) = problem else {
            return Err("no school is prepared".to_string());
        };
        let slots: Vec<u16> = TT_TIMETABLE.with_borrow(|bytes| {
            bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect()
        });
        timetable::cost(problem, &slots)
    });
    let json = match score {
        Ok(cost) => serde_json::json!({ "cost": cost }),
        Err(error) => serde_json::json!({ "error": error }),
    };
    TT_OUT.with_borrow_mut(|out| {
        out.clear();
        serde_json::to_writer(&mut *out, &json).expect("JSON of plain values");
        out.len() as i32
    })
}

/// The last score; valid until the next one.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn tt_out() -> *const u8 {
    TT_OUT.with_borrow(|out| out.as_ptr())
}

thread_local! {
    /// Sequence alignment (spec 0024): the FASTA text of the database as written by
    /// JavaScript, then its sequences as letter codes, kept between units.
    static SW_TEXT: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    static SW_DB: std::cell::RefCell<Vec<Vec<u8>>> = const { std::cell::RefCell::new(Vec::new()) };
    static SW_ALPHABET: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
    static SW_QUERY: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The last search's hits: target, score, query end, target end, four `u32` each.
    static SW_HITS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn sw_alphabet(code: u32) -> Option<kernels::sw::Alphabet> {
    match code {
        0 => Some(kernels::sw::Alphabet::Dna),
        1 => Some(kernels::sw::Alphabet::Protein),
        _ => None,
    }
}

/// Room for a database of `len` bytes of FASTA; JavaScript writes it there before
/// [`sw_load`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_database(len: u32) -> *mut u8 {
    SW_TEXT.with_borrow_mut(|text| {
        text.clear();
        text.resize(len as usize, 0);
        text.as_mut_ptr()
    })
}

/// Reads the database written at [`sw_database`] for alphabet 0 (DNA) or 1 (protein)
/// and keeps its sequences; the text is dropped. Returns the number of sequences, or −1
/// if it is not FASTA.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_load(alphabet: u32) -> i32 {
    let Some(a) = sw_alphabet(alphabet) else {
        return -1;
    };
    let text = SW_TEXT.with_borrow_mut(std::mem::take);
    let Ok(records) = kernels::sw::parse_fasta(&text) else {
        return -1;
    };
    SW_ALPHABET.set(alphabet);
    SW_DB.with_borrow_mut(|db| {
        *db = records.iter().map(|r| a.encode(&r.sequence)).collect();
        db.len() as i32
    })
}

/// Room for a query of `len` letters; JavaScript writes it there before [`sw_search`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_query(len: u32) -> *mut u8 {
    SW_QUERY.with_borrow_mut(|q| {
        q.clear();
        q.resize(len as usize, 0);
        q.as_mut_ptr()
    })
}

/// One unit: the query against sequences `first..last` of the loaded database, the best
/// `top` hits kept. Returns how many, read at [`sw_hits`], or −1 if the range is outside
/// the database or none is loaded.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_search(first: u32, last: u32, top: u32) -> i32 {
    let Some(a) = sw_alphabet(SW_ALPHABET.get()) else {
        return -1;
    };
    let query = SW_QUERY.with_borrow(|q| a.encode(q));
    let hits = SW_DB.with_borrow(|db| {
        let range = db.get(first as usize..last as usize)?;
        let targets: Vec<&[u8]> = range.iter().map(Vec::as_slice).collect();
        Some(kernels::sw::search(
            a,
            &query,
            first,
            &targets,
            top as usize,
        ))
    });
    let Some(hits) = hits else {
        return -1;
    };
    SW_HITS.with_borrow_mut(|out| {
        out.clear();
        for h in &hits {
            out.extend([h.target, h.score as u32, h.query_end, h.target_end]);
        }
        hits.len() as i32
    })
}

/// The last search's hits; valid until the next search.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_hits() -> *const u32 {
    SW_HITS.with_borrow(|out| out.as_ptr())
}

thread_local! {
    /// The GPU kernel's input for a range of the loaded database (spec 0024, phase 2):
    /// per sequence its first word, length, first edge column and 0; then the codes,
    /// four per word.
    static SW_SPANS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    static SW_WORDS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    static SW_TABLE: std::cell::RefCell<Vec<i32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Packs sequences `first..last` of the loaded database for the GPU kernel. Returns the
/// number of code words, read at [`sw_words`] (spans at [`sw_spans`]), or −1 if the
/// range is outside the database.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_pack(first: u32, last: u32) -> i32 {
    SW_DB.with_borrow(|db| {
        let Some(range) = db.get(first as usize..last as usize) else {
            return -1;
        };
        let (mut spans, mut words) = (Vec::new(), Vec::new());
        let mut edge = 0u32;
        for seq in range {
            spans.extend([words.len() as u32, seq.len() as u32, edge, 0]);
            words.extend(kernels::sw::pack(seq));
            edge += seq.len() as u32;
        }
        SW_SPANS.set(spans);
        let n = words.len() as i32;
        SW_WORDS.set(words);
        n
    })
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_spans() -> *const u32 {
    SW_SPANS.with_borrow(|s| s.as_ptr())
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_words() -> *const u32 {
    SW_WORDS.with_borrow(|w| w.as_ptr())
}

/// The query written at [`sw_query`], encoded for the loaded database's alphabet and
/// packed four letters to a word, at [`sw_words`]. Returns the number of words, or −1
/// when no database is loaded.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_pack_query() -> i32 {
    let Some(a) = sw_alphabet(SW_ALPHABET.get()) else {
        return -1;
    };
    let words = SW_QUERY.with_borrow(|q| kernels::sw::pack(&a.encode(q)));
    let n = words.len() as i32;
    SW_WORDS.set(words);
    n
}

/// The substitution table of alphabet 0 (DNA) or 1 (protein), `letters × letters`;
/// returns `letters`, the table at [`sw_table`], or −1.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_table_of(alphabet: u32) -> i32 {
    let Some(a) = sw_alphabet(alphabet) else {
        return -1;
    };
    SW_TABLE.set(a.matrix());
    a.letters() as i32
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_table() -> *const i32 {
    SW_TABLE.with_borrow(|t| t.as_ptr())
}

/// Gap costs of alphabet 0 (DNA) or 1 (protein): open + extend (a gap's first letter)
/// times 65536, plus extend.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn sw_gaps(alphabet: u32) -> i32 {
    match sw_alphabet(alphabet) {
        Some(a) => (a.gap_open() + a.gap_extend()) * 65536 + a.gap_extend(),
        None => -1,
    }
}
