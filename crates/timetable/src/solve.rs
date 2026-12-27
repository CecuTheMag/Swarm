//! One search for a good timetable (spec 0013): a greedy start, then late acceptance
//! hill climbing (Burke and Bykov). A search is a pure function of the problem and its
//! [`Search`], so two devices running the same unit return the same timetable.

use crate::{
    cost::{HARD_WEIGHT, Tally},
    problem::Problem,
    rng::Rng,
};

/// History lengths the units of a job cycle through, a portfolio of search styles. Chosen
/// by measurement (docs/measurements.md): at the budgets a unit has (millions of
/// iterations), lengths from 10 to 100 do best; longer ones have no time to settle.
pub const HISTORY_LENGTHS: [u32; 4] = [10, 20, 50, 100];

/// One unit's search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Search {
    pub seed: u64,
    pub iterations: u32,
    /// How many steps back a candidate may be compared with (`L`).
    pub history: u32,
}

impl Search {
    /// The search of unit `index` of a job with `seed`: its own random numbers, and the
    /// portfolio's history lengths in turn. Every device derives it the same way.
    pub fn unit(seed: u32, index: u32, iterations: u32) -> Self {
        Search {
            seed: u64::from(seed) << 32 | u64::from(index),
            iterations,
            history: HISTORY_LENGTHS[index as usize % HISTORY_LENGTHS.len()],
        }
    }
}

/// An hour moving to `to`, from `from` (none when it is placed for the first time).
#[derive(Debug, Clone, Copy)]
struct Move {
    hour: usize,
    from: Option<usize>,
    to: usize,
}

/// The parts of the cost a set of moves can change.
#[derive(Debug, Default)]
struct Keys {
    class_days: Vec<(usize, usize)>,
    teacher_days: Vec<(usize, usize)>,
    lesson_days: Vec<(usize, usize)>,
    class_slots: Vec<(usize, usize)>,
    teacher_slots: Vec<(usize, usize)>,
    room_slots: Vec<(usize, usize)>,
    /// Lessons that want doubles, and teachers with a most of days: judged by the week.
    lessons: Vec<usize>,
    teachers: Vec<usize>,
}

fn push<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

impl Keys {
    fn clear(&mut self) {
        self.class_days.clear();
        self.teacher_days.clear();
        self.lesson_days.clear();
        self.class_slots.clear();
        self.teacher_slots.clear();
        self.room_slots.clear();
        self.lessons.clear();
        self.teachers.clear();
    }
}

/// A timetable being searched, with its counts and its cost kept up to date.
pub(crate) struct State<'a> {
    p: &'a Problem,
    tally: Tally,
    /// The slot of each hour; `UNPLACED` before the greedy start places it.
    pub(crate) slots: Vec<u16>,
    pub(crate) cost: u64,
    keys: Keys,
}

const UNPLACED: u16 = u16::MAX;

impl<'a> State<'a> {
    pub(crate) fn new(p: &'a Problem) -> Self {
        let tally = Tally::new(p);
        State {
            p,
            // An empty week lacks the double lessons wanted, and breaks no other rule.
            cost: (0..p.lessons).map(|l| tally.lesson_week_cost(p, l)).sum(),
            tally,
            slots: vec![UNPLACED; p.hours.len()],
            keys: Keys::default(),
        }
    }

    fn collect(&mut self, moves: &[Move]) {
        let (p, k) = (self.p, &mut self.keys);
        k.clear();
        for m in moves {
            let hour = p.hours[m.hour];
            let (c, t, l) = (
                usize::from(hour.class),
                usize::from(hour.teacher),
                usize::from(hour.lesson),
            );
            if p.doubles[l].is_some() {
                push(&mut k.lessons, l);
            }
            if p.teacher_days[t].is_some() {
                push(&mut k.teachers, t);
            }
            for s in m.from.into_iter().chain([m.to]) {
                let d = s / p.periods;
                push(&mut k.class_days, (c, d));
                push(&mut k.teacher_days, (t, d));
                push(&mut k.lesson_days, (l, d));
                push(&mut k.class_slots, (c, s));
                push(&mut k.teacher_slots, (t, s));
                if let Some(r) = hour.room {
                    push(&mut k.room_slots, (usize::from(r), s));
                }
            }
        }
    }

    /// The cost of everything the collected keys cover.
    fn local(&self) -> u64 {
        let (p, t, k) = (self.p, &self.tally, &self.keys);
        k.class_days
            .iter()
            .map(|&(c, d)| t.class_day_cost(p, c, d))
            .chain(
                k.teacher_days
                    .iter()
                    .map(|&(x, d)| t.teacher_day_cost(p, x, d)),
            )
            .chain(
                k.lesson_days
                    .iter()
                    .map(|&(l, d)| t.lesson_day_cost(p, l, d)),
            )
            .chain(k.class_slots.iter().map(|&(c, s)| t.class_clash_cost(c, s)))
            .chain(
                k.teacher_slots
                    .iter()
                    .map(|&(x, s)| t.teacher_clash_cost(x, s)),
            )
            .chain(
                k.room_slots
                    .iter()
                    .map(|&(r, s)| t.room_clash_cost(p, r, s)),
            )
            .chain(k.lessons.iter().map(|&l| t.lesson_week_cost(p, l)))
            .chain(k.teachers.iter().map(|&x| t.teacher_week_cost(p, x)))
            .sum()
    }

    /// The hard cost of hour `h` at `slot` itself: its teacher or class unavailable
    /// there, or the hour away from its pin.
    fn placement(&self, h: usize, slot: usize) -> u64 {
        let (p, hour) = (self.p, self.p.hours[h]);
        let s = p.slots();
        (u64::from(p.teacher_off[usize::from(hour.teacher) * s + slot])
            + u64::from(p.class_off[usize::from(hour.class) * s + slot])
            + u64::from(hour.pin.is_some_and(|pin| usize::from(pin) != slot)))
            * HARD_WEIGHT
    }

    fn apply(&mut self, moves: &[Move]) {
        for m in moves {
            if let Some(from) = m.from {
                self.tally.remove(self.p, m.hour, from);
            }
            self.tally.add(self.p, m.hour, m.to);
            self.slots[m.hour] = m.to as u16;
        }
    }

    fn revert(&mut self, moves: &[Move]) {
        for m in moves.iter().rev() {
            self.tally.remove(self.p, m.hour, m.to);
            match m.from {
                Some(from) => {
                    self.tally.add(self.p, m.hour, from);
                    self.slots[m.hour] = from as u16;
                }
                None => self.slots[m.hour] = UNPLACED,
            }
        }
    }

    /// Applies `moves` and returns the change in cost; `revert` undoes them.
    fn attempt(&mut self, moves: &[Move]) -> i64 {
        self.collect(moves);
        let mut before = self.local();
        for m in moves {
            if let Some(from) = m.from {
                before += self.placement(m.hour, from);
            }
        }
        self.apply(moves);
        let mut after = self.local();
        for m in moves {
            after += self.placement(m.hour, m.to);
        }
        after as i64 - before as i64
    }

    /// Keeps the moves just attempted, and their change in cost.
    pub(crate) fn commit(&mut self, delta: i64) {
        self.cost = (self.cost as i64 + delta) as u64;
    }

    /// Moves hour `h` to `slot` (or places it) and updates the cost.
    pub(crate) fn place(&mut self, h: usize, slot: usize) {
        let from = (self.slots[h] != UNPLACED).then(|| usize::from(self.slots[h]));
        let m = [Move {
            hour: h,
            from,
            to: slot,
        }];
        let delta = self.attempt(&m);
        self.commit(delta);
    }

    /// Places pinned hours at their pins, then every other hour in turn at the slot
    /// where it costs least, in a random order; ties go to the first slot from a random
    /// starting point.
    fn greedy(&mut self, rng: &mut Rng) {
        for (h, hour) in self.p.hours.iter().enumerate() {
            if let Some(pin) = hour.pin {
                self.place(h, usize::from(pin));
            }
        }
        let mut order: Vec<usize> = self.p.free.iter().map(|&h| h as usize).collect();
        for i in (1..order.len()).rev() {
            order.swap(i, rng.below(i + 1));
        }
        let slots = self.p.slots();
        for h in order {
            let offset = rng.below(slots);
            let mut best = (i64::MAX, 0);
            for i in 0..slots {
                let s = (offset + i) % slots;
                let m = [Move {
                    hour: h,
                    from: None,
                    to: s,
                }];
                let delta = self.attempt(&m);
                self.revert(&m);
                if delta < best.0 {
                    best = (delta, s);
                }
            }
            self.place(h, best.1);
        }
    }
}

/// Most classes a chain may reach: a longer one is mostly another name for the same week.
const CHAIN_CLASSES: usize = 32;

/// Class `class` trades what it has at slots `a` and `b`, and so does every class whose
/// teacher or only room would then be needed twice, and so on (a Kempe chain). In a full
/// week a trade within one class nearly always makes a clash; this one makes none. Adds the
/// moves to `moves`; says false if the chain is too long.
fn chain(state: &State, class: u16, a: usize, b: usize, moves: &mut Vec<Move>) -> bool {
    let p = state.p;
    let at = |h: usize| usize::from(state.slots[h]);
    let mut classes = vec![class];
    let mut next = 0;
    while next < classes.len() {
        if classes.len() > CHAIN_CLASSES {
            return false;
        }
        for &h in &p.class_hours[usize::from(classes[next])] {
            let h = h as usize;
            let to = match at(h) {
                s if s == a => b,
                s if s == b => a,
                _ => continue,
            };
            moves.push(Move {
                hour: h,
                from: Some(at(h)),
                to,
            });
            let hour = p.hours[h];
            // The counts say at once that most teachers and rooms are free there.
            let teacher = usize::from(hour.teacher);
            let busy = state.tally.teacher_at[teacher * p.slots() + to] > 0;
            let mut follow = |hours: &[u32]| {
                for &o in hours {
                    if at(o as usize) == to {
                        push(&mut classes, p.hours[o as usize].class);
                    }
                }
            };
            if busy {
                follow(&p.teacher_hours[teacher]);
            }
            if let Some(r) = hour.room.map(usize::from)
                && p.room_count[r] == 1
                && state.tally.room_at[r * p.slots() + to] > 0
            {
                follow(&p.room_hours[r]);
            }
        }
        next += 1;
    }
    true
}

/// A chain from hour `h` to a random slot; for an hour of a double lesson, two chains that
/// take both its hours: broken in two on the way, a double would cost too much to move.
fn chain_move(state: &State, rng: &mut Rng, h: usize, moves: &mut Vec<Move>) -> bool {
    let p = state.p;
    let (hour, s) = (p.hours[h], usize::from(state.slots[h]));
    let double = p.has_doubles
        && (s + 1) % p.periods != 0
        && p.class_hours[usize::from(hour.class)].iter().any(|&o| {
            p.hours[o as usize].lesson == hour.lesson
                && usize::from(state.slots[o as usize]) == s + 1
        });
    if double && rng.below(2) == 0 {
        let to = rng.below(p.days) * p.periods + rng.below(p.periods - 1);
        // Two places that overlap would move an hour twice.
        return to.abs_diff(s) > 1
            && chain(state, hour.class, s, to, moves)
            && chain(state, hour.class, s + 1, to + 1, moves);
    }
    let to = rng.below(p.slots());
    to != s && chain(state, hour.class, s, to, moves)
}

/// Searches for a good timetable and returns the best one it found: one slot per hour,
/// in lesson order.
pub fn solve(problem: &Problem, search: Search) -> Vec<u16> {
    let mut rng = Rng::new(search.seed);
    let mut state = State::new(problem);
    state.greedy(&mut rng);

    // Only free hours move; with no pins they are every hour, in order, so a school
    // without pins draws the same random numbers as before pins existed.
    let free = &problem.free;
    let slots = problem.slots();
    let history_len = search.history.max(1) as usize;
    let mut history = vec![state.cost; history_len];
    let mut best_cost = state.cost;
    let mut best = state.slots.clone();
    // Whether the current timetable is the best so far: it is copied only when the
    // search is about to leave it, not on every improvement.
    let mut at_best = true;
    let mut moves = Vec::new();

    // A chain counts for the hours it moves, so that a unit is about as much work in every
    // school; without the newer rules each step counts for one.
    let (mut i, mut step) = (0, 1);
    while i < search.iterations as usize {
        i += std::mem::replace(&mut step, 1);
        if best_cost == 0 || free.is_empty() {
            break;
        }
        // Either one hour moves to another slot, or two hours of one class trade slots, or,
        // with the newer rules only (any other school is searched as ever), a chain.
        let h1 = free[rng.below(free.len())] as usize;
        let s1 = usize::from(state.slots[h1]);
        let class = &problem.class_hours[usize::from(problem.hours[h1].class)];
        moves.clear();
        if problem.newer && rng.below(2) == 0 {
            let whole = chain_move(&state, &mut rng, h1, &mut moves);
            step = 1 + moves.len() / 4;
            if !whole {
                continue;
            }
        } else if rng.below(2) == 0 && class.len() > 1 {
            let h2 = class[rng.below(class.len())] as usize;
            let s2 = usize::from(state.slots[h2]);
            if h2 == h1 || s2 == s1 {
                continue;
            }
            for (hour, from, to) in [(h1, s1, s2), (h2, s2, s1)] {
                moves.push(Move {
                    hour,
                    from: Some(from),
                    to,
                });
            }
        } else {
            let to = rng.below(slots);
            if to == s1 {
                continue;
            }
            moves.push(Move {
                hour: h1,
                from: Some(s1),
                to,
            });
        }
        let moves = &moves[..];

        let delta = state.attempt(moves);
        let candidate = (state.cost as i64 + delta) as u64;
        let v = (i - 1) % history_len;
        if candidate <= state.cost || candidate <= history[v] {
            if at_best && candidate > best_cost {
                // Leaving the best timetable so far: keep a copy of it first.
                state.revert(moves);
                best.copy_from_slice(&state.slots);
                state.apply(moves);
                at_best = false;
            }
            state.commit(delta);
            if state.cost < best_cost {
                best_cost = state.cost;
                at_best = true;
            }
        } else {
            state.revert(moves);
        }
        history[v] = state.cost;
    }
    if at_best {
        best.copy_from_slice(&state.slots);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{cost::cost, sample, testing::tiny};
    use proptest::prelude::*;

    #[test]
    fn the_tiny_school_gets_a_perfect_timetable() {
        let p = Problem::new(&tiny()).unwrap();
        let slots = solve(
            &p,
            Search {
                seed: 1,
                iterations: 10_000,
                history: 500,
            },
        );
        assert_eq!(cost(&p, &slots).unwrap().total, 0);
    }

    #[test]
    fn a_search_is_a_pure_function_of_its_inputs() {
        let p = Problem::new(&sample::school(3, 6)).unwrap();
        let search = Search {
            seed: 42,
            iterations: 20_000,
            history: 1_000,
        };
        assert_eq!(solve(&p, search), solve(&p, search));
        let other = solve(&p, Search { seed: 43, ..search });
        assert_ne!(solve(&p, search), other);
    }

    #[test]
    fn the_best_timetable_is_returned_with_its_true_cost() {
        let p = Problem::new(&sample::school(5, 10)).unwrap();
        let mut costs = Vec::new();
        for iterations in [0, 1_000, 30_000] {
            let slots = solve(
                &p,
                Search {
                    seed: 9,
                    iterations,
                    history: 500,
                },
            );
            assert!(slots.iter().all(|&s| usize::from(s) < p.slots()));
            costs.push(cost(&p, &slots).unwrap().total);
        }
        // More search never returns worse: the greedy start is where it begins.
        assert!(costs.windows(2).all(|w| w[1] <= w[0]), "{costs:?}");
    }

    /// An example school with some hours pinned at random slots: about one lesson in
    /// `one_in`, one or two hours each. Pins may clash or fall where a teacher is away.
    fn pinned_school(seed: u64, classes: usize, one_in: usize) -> crate::School {
        let mut school = sample::school(seed, classes);
        let mut rng = crate::rng::Rng::new(seed ^ 0x5eed);
        let (days, periods) = (usize::from(school.days), usize::from(school.periods));
        for l in &mut school.lessons {
            if rng.below(one_in) != 0 {
                continue;
            }
            for _ in 0..(1 + rng.below(2)).min(usize::from(l.per_week)) {
                let slot = crate::Slot {
                    day: rng.below(days) as u8,
                    period: rng.below(periods) as u8,
                };
                if !l.pinned.contains(&slot) {
                    l.pinned.push(slot);
                }
            }
        }
        school
    }

    /// `school` in two shifts of seven periods, every second class in the second, its
    /// rooms of one kind made one entry with a count, and days of at most seven.
    fn in_two_shifts(mut school: crate::School) -> crate::School {
        school.periods = 14;
        for (i, c) in school.classes.iter_mut().enumerate() {
            let first = if i % 2 == 0 { 0 } else { 7 };
            (c.from, c.to, c.max_per_day) = (Some(first), Some(first + 6), Some(7));
        }
        let rooms = school.rooms.len() as u8;
        if let Some(r) = school.rooms.first_mut() {
            r.count = Some(rooms);
            school.rooms.truncate(1);
            for l in &mut school.lessons {
                l.room = l.room.map(|_| 0);
            }
        }
        school
    }

    #[test]
    fn a_school_of_two_shifts_is_solved_without_a_violation() {
        let school = in_two_shifts(sample::school(5, 10));
        let p = Problem::new(&school).unwrap();
        let slots = solve(&p, Search::unit(1, 1, 300_000));
        let c = cost(&p, &slots).unwrap();
        assert_eq!(c.hard, 0, "{c:?}");
        assert_eq!(c.breakdown.late_starts, 0, "{c:?}");
        for (h, &s) in slots.iter().enumerate() {
            let second = p.hours[h].class % 2 == 1;
            assert_eq!(usize::from(s) % 14 >= 7, second);
        }
    }

    /// `school` with a double lesson wanted wherever there are hours for one, and every
    /// third teacher in on at most three days.
    fn with_doubles(mut school: crate::School) -> crate::School {
        for l in &mut school.lessons {
            l.max_per_day = 2;
            l.doubles = Some(u8::from(l.per_week > 2));
        }
        for t in school.teachers.iter_mut().step_by(3) {
            t.max_days = Some(3);
        }
        school
    }

    #[test]
    fn double_lessons_are_found() {
        let school = with_doubles(sample::school(5, 6));
        let p = Problem::new(&school).unwrap();
        let wanted: u32 = p.doubles.iter().flatten().map(|&n| u32::from(n)).sum();
        let c = cost(&p, &solve(&p, Search::unit(1, 1, 300_000))).unwrap();
        assert_eq!(c.hard, 0, "{c:?}");
        assert!(
            wanted > 10 && c.breakdown.doubles_off <= wanted / 20,
            "{c:?}"
        );
    }

    #[test]
    fn a_school_with_every_hour_pinned_is_returned_as_pinned() {
        let mut school = tiny();
        school.lessons[0].pinned = vec![
            crate::Slot { day: 0, period: 0 },
            crate::Slot { day: 0, period: 1 },
            crate::Slot { day: 1, period: 0 },
        ];
        school.lessons[1].pinned = vec![
            crate::Slot { day: 1, period: 1 },
            crate::Slot { day: 0, period: 2 },
        ];
        let p = Problem::new(&school).unwrap();
        assert!(p.free.is_empty());
        let search = Search {
            seed: 3,
            iterations: 1_000,
            history: 10,
        };
        assert_eq!(solve(&p, search), vec![0, 1, 3, 4, 2]);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// No search moves a pinned hour, whatever the pins, and a search with pins is
        /// still a pure function of its inputs.
        #[test]
        fn pinned_hours_stay_where_they_are_pinned(
            seed in any::<u64>(),
            classes in 1usize..6,
            one_in in 1usize..6,
            iterations in 0u32..5_000,
        ) {
            let p = Problem::new(&pinned_school(seed, classes, one_in)).unwrap();
            let search = Search { seed, iterations, history: 20 };
            let slots = solve(&p, search);
            for (h, hour) in p.hours.iter().enumerate() {
                if let Some(pin) = hour.pin {
                    prop_assert_eq!(slots[h], pin);
                }
            }
            prop_assert_eq!(cost(&p, &slots).unwrap().breakdown.pins_moved, 0);
            prop_assert_eq!(solve(&p, search), slots);
        }

        /// The cost kept up to date move by move equals the cost from scratch, also when
        /// pinned hours are moved off their pins (as a person editing may).
        #[test]
        fn incremental_cost_equals_cost_from_scratch(
            seed in any::<u64>(),
            classes in 1usize..8,
            one_in in 1usize..8,
            shifts in any::<bool>(),
            doubles in any::<bool>(),
            moves in proptest::collection::vec((any::<u32>(), any::<u32>(), any::<bool>()), 1..200),
        ) {
            let mut school = pinned_school(seed, classes, one_in);
            if shifts {
                school = in_two_shifts(school);
            }
            if doubles {
                school = with_doubles(school);
            }
            let p = Problem::new(&school).unwrap();
            let mut state = State::new(&p);
            state.greedy(&mut crate::rng::Rng::new(seed));
            prop_assert_eq!(state.cost, cost(&p, &state.slots).unwrap().total);
            for (a, b, swap) in moves {
                let h1 = a as usize % p.hours.len();
                let s1 = usize::from(state.slots[h1]);
                let class = &p.class_hours[usize::from(p.hours[h1].class)];
                let ms: Vec<Move> = if swap && !class.is_empty() {
                    let h2 = class[b as usize % class.len()] as usize;
                    let s2 = usize::from(state.slots[h2]);
                    vec![
                        Move { hour: h1, from: Some(s1), to: s2 },
                        Move { hour: h2, from: Some(s2), to: s1 },
                    ]
                } else {
                    vec![Move { hour: h1, from: Some(s1), to: b as usize % p.slots() }]
                };
                let delta = state.attempt(&ms);
                if b % 3 == 0 {
                    state.revert(&ms);
                } else {
                    state.commit(delta);
                }
                prop_assert_eq!(state.cost, cost(&p, &state.slots).unwrap().total);
            }
        }
    }
}
