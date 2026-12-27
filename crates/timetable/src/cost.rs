//! What a timetable costs (spec 0013). Lower is better; a timetable without hard
//! violations is valid. The same counts serve the search, which updates them as hours
//! move, and the coordinator, which recomputes them for every timetable a device sends.

use crate::problem::Problem;
use serde::{Deserialize, Serialize};

/// A hard violation outweighs any amount of soft ones in a real school.
pub const HARD_WEIGHT: u64 = 1_000_000;

const CLASS_GAP: u64 = 100;
const LATE_START: u64 = 30;
const SUBJECT_EXCESS: u64 = 50;
const TEACHER_EXCESS: u64 = 20;
const TEACHER_GAP: u64 = 5;
const CLASS_OVERLOAD: u64 = 20;
const DOUBLE_OFF: u64 = 20;
const TEACHER_DAY: u64 = 40;

/// How many times each rule is broken.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "TtBreakdown"))]
pub struct Breakdown {
    /// Extra lessons of a teacher or class at one slot, or of a room beyond how many there are.
    pub clashes: u32,
    /// Lessons at a slot their teacher or class is unavailable.
    pub unavailable: u32,
    /// Pinned hours away from their pin (spec 0015). Absent from results of before.
    #[serde(default)]
    pub pins_moved: u32,
    /// Periods of a class beyond the most it may have in a day (spec 0062).
    #[serde(default)]
    pub class_excess: u32,
    /// Empty periods inside a class's day.
    pub class_gaps: u32,
    /// Empty periods of a class's shift before its first lesson of the day.
    pub late_starts: u32,
    /// Hours of a subject beyond its most in a day, or apart from the others of the day
    /// where double lessons are wanted.
    pub subject_excess: u32,
    /// Periods of a teacher beyond their most in a day.
    pub teacher_excess: u32,
    /// Empty periods inside a teacher's day.
    pub teacher_gaps: u32,
    /// Periods of a class beyond an even spread over the week.
    pub class_overload: u32,
    /// Double lessons missing, or beyond those wanted (spec 0062).
    #[serde(default)]
    pub doubles_off: u32,
    /// Days a teacher comes in beyond the most they should (spec 0062).
    #[serde(default)]
    pub teacher_days: u32,
}

impl Breakdown {
    pub fn hard(&self) -> u32 {
        self.clashes + self.unavailable + self.pins_moved + self.class_excess
    }

    pub fn soft(&self) -> u64 {
        u64::from(self.class_gaps) * CLASS_GAP
            + u64::from(self.late_starts) * LATE_START
            + u64::from(self.subject_excess) * SUBJECT_EXCESS
            + u64::from(self.teacher_excess) * TEACHER_EXCESS
            + u64::from(self.teacher_gaps) * TEACHER_GAP
            + u64::from(self.class_overload) * CLASS_OVERLOAD
            + u64::from(self.doubles_off) * DOUBLE_OFF
            + u64::from(self.teacher_days) * TEACHER_DAY
    }

    pub fn total(&self) -> u64 {
        u64::from(self.hard()) * HARD_WEIGHT + self.soft()
    }
}

/// A timetable's cost, with the rules it breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, rename = "TtCost"))]
pub struct Cost {
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub total: u64,
    pub hard: u32,
    #[cfg_attr(feature = "ts", ts(type = "number"))]
    pub soft: u64,
    pub breakdown: Breakdown,
}

impl From<Breakdown> for Cost {
    fn from(breakdown: Breakdown) -> Self {
        Cost {
            total: breakdown.total(),
            hard: breakdown.hard(),
            soft: breakdown.soft(),
            breakdown,
        }
    }
}

/// The cost of `slots`, one slot per hour of `problem` in order, computed from scratch.
/// Refuses a timetable of the wrong length or with a slot outside the week.
pub fn cost(problem: &Problem, slots: &[u16]) -> Result<Cost, String> {
    if slots.len() != problem.hours.len() {
        return Err(format!(
            "{} slots for {} lesson hours",
            slots.len(),
            problem.hours.len()
        ));
    }
    if let Some(i) = slots
        .iter()
        .position(|&s| usize::from(s) >= problem.slots())
    {
        return Err(format!("hour {i}: slot {} is outside the week", slots[i]));
    }
    let mut tally = Tally::new(problem);
    for (h, &s) in slots.iter().enumerate() {
        tally.add(problem, h, usize::from(s));
    }
    Ok(tally.breakdown(problem, slots).into())
}

/// Counts of hours by entity and slot, from which every rule is evaluated. The search
/// keeps one up to date as hours move.
#[derive(Debug, Clone)]
pub(crate) struct Tally {
    slots: usize,
    periods: usize,
    pub(crate) class_at: Vec<u16>,
    pub(crate) teacher_at: Vec<u16>,
    pub(crate) room_at: Vec<u16>,
    /// Hours of each lesson on each day.
    pub(crate) lesson_day: Vec<u16>,
    /// Hours of each lesson at each slot; kept only if some lesson wants doubles.
    lesson_at: Vec<u16>,
}

/// Extra items beyond the first at one place.
fn extra(n: u16) -> u64 {
    beyond(n, 1)
}

/// Items beyond the `most` a place holds.
fn beyond(n: u16, most: u8) -> u64 {
    u64::from(n.saturating_sub(u16::from(most)))
}

/// Occupied periods, empty periods inside the day, and empty periods before the first
/// lesson, of one day of `counts` (one entry per period).
fn shape(counts: &[u16]) -> (u64, u64, u64) {
    let Some(first) = counts.iter().position(|&n| n > 0) else {
        return (0, 0, 0);
    };
    let last = counts
        .iter()
        .rposition(|&n| n > 0)
        .expect("one is occupied");
    let occupied = counts[first..=last].iter().filter(|&&n| n > 0).count();
    let span = last - first + 1;
    (occupied as u64, (span - occupied) as u64, first as u64)
}

impl Tally {
    pub(crate) fn new(p: &Problem) -> Self {
        let slots = p.slots();
        Tally {
            slots,
            periods: p.periods,
            class_at: vec![0; p.classes * slots],
            teacher_at: vec![0; p.teachers * slots],
            room_at: vec![0; p.rooms * slots],
            lesson_day: vec![0; p.lessons * p.days],
            lesson_at: vec![0; if p.has_doubles { p.lessons * slots } else { 0 }],
        }
    }

    pub(crate) fn add(&mut self, p: &Problem, h: usize, slot: usize) {
        let hour = p.hours[h];
        self.class_at[usize::from(hour.class) * self.slots + slot] += 1;
        self.teacher_at[usize::from(hour.teacher) * self.slots + slot] += 1;
        if let Some(r) = hour.room {
            self.room_at[usize::from(r) * self.slots + slot] += 1;
        }
        self.lesson_day[usize::from(hour.lesson) * p.days + slot / self.periods] += 1;
        if p.has_doubles {
            self.lesson_at[usize::from(hour.lesson) * self.slots + slot] += 1;
        }
    }

    pub(crate) fn remove(&mut self, p: &Problem, h: usize, slot: usize) {
        let hour = p.hours[h];
        self.class_at[usize::from(hour.class) * self.slots + slot] -= 1;
        self.teacher_at[usize::from(hour.teacher) * self.slots + slot] -= 1;
        if let Some(r) = hour.room {
            self.room_at[usize::from(r) * self.slots + slot] -= 1;
        }
        self.lesson_day[usize::from(hour.lesson) * p.days + slot / self.periods] -= 1;
        if p.has_doubles {
            self.lesson_at[usize::from(hour.lesson) * self.slots + slot] -= 1;
        }
    }

    fn day<'a>(&self, at: &'a [u16], entity: usize, day: usize) -> &'a [u16] {
        let start = entity * self.slots + day * self.periods;
        &at[start..start + self.periods]
    }

    /// Gaps, late start, overload and forbidden length of a class's day.
    fn class_day(&self, p: &Problem, c: usize, d: usize) -> (u64, u64, u64, u64) {
        let (occupied, gaps, first) = shape(self.day(&self.class_at, c, d));
        let late = first.saturating_sub(u64::from(p.class_first[c]));
        let over = occupied.saturating_sub(u64::from(p.class_cap[c]));
        let excess = occupied.saturating_sub(u64::from(p.class_max[c]));
        (gaps, late, over, excess)
    }

    /// Gaps and excess periods of a teacher's day.
    fn teacher_day(&self, p: &Problem, t: usize, d: usize) -> (u64, u64) {
        let (occupied, gaps, _) = shape(self.day(&self.teacher_at, t, d));
        (gaps, occupied.saturating_sub(u64::from(p.teacher_max[t])))
    }

    pub(crate) fn class_day_cost(&self, p: &Problem, c: usize, d: usize) -> u64 {
        let (gaps, late, over, excess) = self.class_day(p, c, d);
        gaps * CLASS_GAP + late * LATE_START + over * CLASS_OVERLOAD + excess * HARD_WEIGHT
    }

    pub(crate) fn teacher_day_cost(&self, p: &Problem, t: usize, d: usize) -> u64 {
        let (gaps, excess) = self.teacher_day(p, t, d);
        gaps * TEACHER_GAP + excess * TEACHER_EXCESS
    }

    pub(crate) fn lesson_day_cost(&self, p: &Problem, l: usize, d: usize) -> u64 {
        u64::from(self.lesson_day[l * p.days + d].saturating_sub(u16::from(p.lesson_max[l])))
            * SUBJECT_EXCESS
    }

    /// Of a lesson that says how many doubles it wants: hours apart from the others of
    /// their day, and doubles missing or too many.
    fn lesson_week(&self, p: &Problem, l: usize) -> (u64, u64) {
        let Some(wanted) = p.doubles[l] else {
            return (0, 0);
        };
        let (mut apart, mut made) = (0, 0);
        for d in 0..p.days {
            if self.lesson_day[l * p.days + d] < 2 {
                continue;
            }
            let day = self.day(&self.lesson_at, l, d);
            let runs = day.split(|&n| n == 0).filter(|run| !run.is_empty());
            let (mut count, mut long) = (0, false);
            for run in runs {
                count += 1;
                long |= run.len() > 1;
            }
            apart += count - 1;
            made += u64::from(long);
        }
        (apart, made.abs_diff(u64::from(wanted)))
    }

    pub(crate) fn lesson_week_cost(&self, p: &Problem, l: usize) -> u64 {
        let (apart, off) = self.lesson_week(p, l);
        apart * SUBJECT_EXCESS + off * DOUBLE_OFF
    }

    /// Days a teacher comes in beyond the most they should.
    fn teacher_week(&self, p: &Problem, t: usize) -> u64 {
        let Some(most) = p.teacher_days[t] else {
            return 0;
        };
        let days = (0..p.days).filter(|&d| self.day(&self.teacher_at, t, d).iter().any(|&n| n > 0));
        (days.count() as u64).saturating_sub(u64::from(most))
    }

    pub(crate) fn teacher_week_cost(&self, p: &Problem, t: usize) -> u64 {
        self.teacher_week(p, t) * TEACHER_DAY
    }

    pub(crate) fn class_clash_cost(&self, c: usize, slot: usize) -> u64 {
        extra(self.class_at[c * self.slots + slot]) * HARD_WEIGHT
    }

    pub(crate) fn teacher_clash_cost(&self, t: usize, slot: usize) -> u64 {
        extra(self.teacher_at[t * self.slots + slot]) * HARD_WEIGHT
    }

    pub(crate) fn room_clash_cost(&self, p: &Problem, r: usize, slot: usize) -> u64 {
        beyond(self.room_at[r * self.slots + slot], p.room_count[r]) * HARD_WEIGHT
    }

    /// Every rule over the whole timetable.
    fn breakdown(&self, p: &Problem, slots: &[u16]) -> Breakdown {
        let mut b = Breakdown::default();
        let clashes = |at: &[u16]| at.iter().map(|&n| extra(n)).sum::<u64>() as u32;
        b.clashes = clashes(&self.class_at) + clashes(&self.teacher_at);
        for (at, &count) in self.room_at.chunks(self.slots).zip(&p.room_count) {
            b.clashes += at.iter().map(|&n| beyond(n, count)).sum::<u64>() as u32;
        }
        for (h, &s) in slots.iter().enumerate() {
            let (hour, s) = (p.hours[h], usize::from(s));
            b.unavailable += u32::from(p.teacher_off[usize::from(hour.teacher) * self.slots + s])
                + u32::from(p.class_off[usize::from(hour.class) * self.slots + s]);
            b.pins_moved += u32::from(hour.pin.is_some_and(|pin| usize::from(pin) != s));
        }
        for l in 0..p.lessons {
            let (apart, off) = self.lesson_week(p, l);
            b.subject_excess += apart as u32;
            b.doubles_off += off as u32;
        }
        b.teacher_days = (0..p.teachers)
            .map(|t| self.teacher_week(p, t))
            .sum::<u64>() as u32;
        for d in 0..p.days {
            for c in 0..p.classes {
                let (gaps, late, over, excess) = self.class_day(p, c, d);
                b.class_excess += excess as u32;
                b.class_gaps += gaps as u32;
                b.late_starts += late as u32;
                b.class_overload += over as u32;
            }
            for t in 0..p.teachers {
                let (gaps, excess) = self.teacher_day(p, t, d);
                b.teacher_gaps += gaps as u32;
                b.teacher_excess += excess as u32;
            }
            for l in 0..p.lessons {
                b.subject_excess += u32::from(
                    self.lesson_day[l * p.days + d].saturating_sub(u16::from(p.lesson_max[l])),
                );
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::tiny;

    /// The slot of `day`, `period` in the tiny school (3 periods a day).
    fn at(day: u16, period: u16) -> u16 {
        day * 3 + period
    }

    #[test]
    fn a_clean_timetable_costs_nothing() {
        let p = Problem::new(&tiny()).unwrap();
        // 8А maths: day 0 periods 0–1 (max 2 a day), day 1 period 0. 8Б PE: periods 0
        // of both days.
        let slots = [at(0, 0), at(0, 1), at(1, 0), at(0, 0), at(1, 0)];
        let c = cost(&p, &slots).unwrap();
        assert_eq!(c.breakdown, Breakdown::default());
        assert_eq!(c.total, 0);
    }

    #[test]
    fn each_rule_is_counted() {
        let p = Problem::new(&tiny()).unwrap();
        // Two maths hours of 8А at one slot (a class and a teacher clash), the third at
        // day 1 period 2, when Петрова is unavailable. 8Б has both PE hours on day 0.
        let slots = [at(0, 0), at(0, 0), at(1, 2), at(0, 1), at(0, 2)];
        let c = cost(&p, &slots).unwrap();
        assert_eq!(
            c.breakdown,
            Breakdown {
                clashes: 2,
                unavailable: 1,
                // 8А starts day 1 at period 2, 8Б day 0 at period 1.
                late_starts: 3,
                // PE twice on day 0, at most once a day.
                subject_excess: 1,
                ..Breakdown::default()
            }
        );
        assert_eq!((c.hard, c.soft), (3, 3 * 30 + 50));
        assert_eq!(c.total, 3 * HARD_WEIGHT + 140);
    }

    #[test]
    fn gaps_and_overload() {
        let p = Problem::new(&tiny()).unwrap();
        // 8А: periods 0 and 2 of day 0 with a gap, third hour day 1 period 0.
        let slots = [at(0, 0), at(0, 2), at(1, 0), at(0, 0), at(1, 0)];
        let c = cost(&p, &slots).unwrap();
        assert_eq!(c.breakdown.class_gaps, 1);
        // Петрова teaches periods 0 and 2 of day 0: one gap.
        assert_eq!(c.breakdown.teacher_gaps, 1);
        assert_eq!(c.hard, 0);
        assert_eq!(c.soft, 100 + 5);
    }

    #[test]
    fn a_pinned_hour_away_from_its_pin_is_a_hard_violation() {
        let mut school = tiny();
        school.lessons[1].pinned = vec![crate::Slot { day: 1, period: 0 }];
        let p = Problem::new(&school).unwrap();
        // The clean timetable has 8Б's first PE hour at day 0 period 0, not its pin.
        let slots = [at(0, 0), at(0, 1), at(1, 0), at(0, 0), at(1, 0)];
        let c = cost(&p, &slots).unwrap();
        assert_eq!(
            c.breakdown,
            Breakdown {
                pins_moved: 1,
                ..Breakdown::default()
            }
        );
        assert_eq!((c.hard, c.total), (1, HARD_WEIGHT));
        // The PE hours trade places: the pinned one is home, the timetable is clean.
        let home = [at(0, 0), at(0, 1), at(1, 0), at(1, 0), at(0, 0)];
        assert_eq!(cost(&p, &home).unwrap().total, 0);
    }

    #[test]
    fn a_shift_shared_rooms_and_a_longest_day() {
        let mut school = tiny();
        // 8А comes from the second period; its day has at most two.
        (school.classes[0].from, school.classes[0].max_per_day) = (Some(1), Some(2));
        // 8А's maths needs the gym's kind of room too, and there are two.
        school.lessons[0].room = Some(0);
        school.teachers[0].unavailable.clear();
        school.rooms[0].count = Some(2);
        let p = Problem::new(&school).unwrap();
        // Both classes in the two rooms at day 0 period 1; 8А never starts late.
        let slots = [at(0, 1), at(0, 2), at(1, 1), at(0, 1), at(1, 0)];
        let c = cost(&p, &slots).unwrap();
        // Only 8Б, of no shift, starts its first day late.
        let late = Breakdown {
            late_starts: 1,
            ..Breakdown::default()
        };
        assert_eq!(c.breakdown, late);
        // With one room, that is a clash.
        school.rooms[0].count = None;
        let one = cost(&Problem::new(&school).unwrap(), &slots).unwrap();
        assert_eq!(one.breakdown.clashes, 1);
        // Before the shift, and three hours in a day of at most two.
        let early = [at(0, 0), at(0, 1), at(0, 2), at(1, 1), at(1, 0)];
        let b = cost(&p, &early).unwrap().breakdown;
        assert_eq!((b.unavailable, b.class_excess, b.hard()), (1, 1, 2));
    }

    #[test]
    fn double_lessons_and_a_teachers_days() {
        let mut school = tiny();
        school.lessons[0].doubles = Some(1);
        school.teachers[0].max_days = Some(1);
        let p = Problem::new(&school).unwrap();
        let of = |slots: [u16; 5]| cost(&p, &slots).unwrap().breakdown;
        // Maths: two in a row on day 0, one on day 1. Only Петрова's second day is wrong.
        let double = of([at(0, 0), at(0, 1), at(1, 0), at(0, 0), at(1, 0)]);
        let day = Breakdown {
            teacher_days: 1,
            ..Breakdown::default()
        };
        assert_eq!((double, double.soft()), (day, 40));
        // The two of day 0 apart: no double, and a subject twice in the day.
        let apart = of([at(0, 0), at(0, 2), at(1, 0), at(0, 0), at(1, 0)]);
        assert_eq!((apart.doubles_off, apart.subject_excess), (1, 1));
        // Three in a row are one double and one too many in the day.
        let three = of([at(0, 0), at(0, 1), at(0, 2), at(0, 0), at(1, 0)]);
        let long = (three.doubles_off, three.subject_excess, three.teacher_days);
        assert_eq!(long, (0, 1, 0));
        // None wanted: the double is what is wrong.
        school.lessons[0].doubles = Some(0);
        let p = Problem::new(&school).unwrap();
        let slots = [at(0, 0), at(0, 1), at(1, 0), at(0, 0), at(1, 0)];
        assert_eq!(cost(&p, &slots).unwrap().breakdown.doubles_off, 1);
    }

    #[test]
    fn malformed_timetables_are_refused() {
        let p = Problem::new(&tiny()).unwrap();
        assert!(
            cost(&p, &[0, 1, 2, 3])
                .unwrap_err()
                .contains("4 slots for 5")
        );
        assert!(
            cost(&p, &[0, 1, 2, 3, 6])
                .unwrap_err()
                .contains("outside the week")
        );
    }
}
