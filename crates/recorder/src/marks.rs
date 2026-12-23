//! Метки и длина клипа. Ручная метка держит всё с себя до сохранения, автоматическая
//! только раздвигает обычный клип.

use crate::history::SECOND;

#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// Обычный клип, когда меток рядом нет.
    pub usual: i64,
    /// До такой длины его раздвигают автоматические метки.
    pub longest: i64,
    /// Запас перед меткой: что к моменту привело.
    pub lead: i64,
    /// Метки ближе друг к другу относятся к одному моменту.
    pub near: i64,
    /// Через столько ручная метка без сохранения считается забытой.
    pub forget: i64,
}

#[derive(Default)]
pub struct Marks {
    manual: Vec<i64>,
    auto: Vec<i64>,
    /// До этого времени метка держит ещё и серию убийств, случившуюся после неё.
    also_until: Option<i64>,
}

impl Marks {
    pub fn add_manual(&mut self, at: i64) {
        self.manual.push(at);
    }

    pub fn add_auto(&mut self, at: i64, rules: &Rules) {
        self.auto.retain(|&mark| at - mark < rules.longest * 2);
        self.auto.push(at);
    }

    /// С какого времени нельзя забывать.
    pub fn pin(&self, rules: &Rules) -> Option<i64> {
        self.manual.iter().min().map(|first| first - rules.lead)
    }

    /// Начало клипа, если его сохраняют в момент `to`.
    pub fn clip_start(&self, to: i64, rules: &Rules) -> i64 {
        let start = self.auto_start(to, rules);
        self.pin(rules).map_or(start, |pin| pin.min(start))
    }

    /// Идём от нажатия назад по цепочке близких меток, но не дальше предела.
    fn auto_start(&self, to: i64, rules: &Rules) -> i64 {
        let mut reached = to;
        for &mark in self.auto.iter().rev().filter(|&&mark| mark <= to) {
            if reached - mark > rules.near {
                break;
            }
            reached = mark;
        }
        let wanted = if reached == to { to } else { reached - rules.lead };
        wanted.min(to - rules.usual).max(to - rules.longest)
    }

    pub fn is_forgotten(&self, now: i64, rules: &Rules) -> bool {
        self.manual.iter().min().is_some_and(|first| now - first > rules.forget)
    }

    pub fn count_manual(&self) -> usize {
        self.manual.len()
    }

    pub fn hold_until(&mut self, to: i64) {
        self.also_until = self.also_until.max(Some(to));
    }

    /// Чем заканчивается момент, если его так и не сохранили.
    pub fn end(&self, rules: &Rules) -> Option<i64> {
        let last = self.manual.iter().max()? + rules.usual;
        Some(self.also_until.map_or(last, |until| until.max(last)))
    }

    /// Всё до `to` уже в клипе. Метка, поставленная после нажатия, остаётся.
    pub fn clear_until(&mut self, to: i64) {
        self.manual.retain(|&mark| mark > to);
        self.auto.retain(|&mark| mark > to);
        self.also_until = self.also_until.filter(|&until| until > to && !self.manual.is_empty());
    }
}

/// Серия убийств за раунд. Не сохранил сам — уйдёт в черновики.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Streak {
    pub from: i64,
    pub last: i64,
    pub kills: usize,
}

impl Streak {
    /// Серия целиком попала в клип с такими краями.
    pub fn is_inside(&self, from: i64, to: i64) -> bool {
        self.from >= from && self.last <= to
    }

    /// Следующее убийство того же раунда продолжает серию, иначе это уже новая.
    pub fn grow(current: Option<Streak>, at: i64, in_round: usize, rules: &Rules) -> Streak {
        let from = current.filter(|s| in_round > s.kills).map_or(at - rules.lead, |s| s.from);
        Streak { from, last: at, kills: in_round }
    }
}

impl Rules {
    pub fn new(usual: u32, longest: u32, lead: u32, forget_minutes: u32) -> Self {
        const NEAR_SECONDS: i64 = 30;
        Self {
            usual: usual as i64 * SECOND,
            longest: longest.max(usual) as i64 * SECOND,
            lead: lead as i64 * SECOND,
            near: NEAR_SECONDS * SECOND,
            forget: forget_minutes as i64 * 60 * SECOND,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    fn rules() -> Rules {
        Rules::new(45, 90, 12, 30)
    }

    fn auto(times: &[i64]) -> Marks {
        let mut marks = Marks::default();
        times.iter().for_each(|&t| marks.add_auto(t * S, &rules()));
        marks
    }

    #[test]
    fn without_marks_the_clip_is_usual() {
        assert_eq!(Marks::default().clip_start(1000 * S, &rules()), 955 * S);
    }

    #[test]
    fn a_fresh_auto_mark_inside_changes_nothing() {
        assert_eq!(auto(&[980]).clip_start(1000 * S, &rules()), 955 * S);
    }

    #[test]
    fn a_chain_of_kills_stretches_the_clip_with_a_lead() {
        // 1000 → 975 → 950 → 940: каждая рядом с соседней.
        assert_eq!(auto(&[940, 950, 975]).clip_start(1000 * S, &rules()), 928 * S);
    }

    #[test]
    fn a_far_kill_is_another_story() {
        assert_eq!(auto(&[930, 975]).clip_start(1000 * S, &rules()), 955 * S);
        assert_eq!(auto(&[960]).clip_start(1000 * S, &rules()), 955 * S);
    }

    #[test]
    fn auto_marks_never_pass_the_limit() {
        assert_eq!(auto(&[900, 915, 930, 945, 960, 975, 990]).clip_start(1000 * S, &rules()), 910 * S);
    }

    #[test]
    fn manual_marks_reach_back_as_far_as_needed() {
        let mut marks = auto(&[990]);
        for t in [400, 700, 950] {
            marks.add_manual(t * S);
        }
        assert_eq!(marks.pin(&rules()), Some(388 * S));
        assert_eq!(marks.clip_start(1000 * S, &rules()), 388 * S);
        marks.add_manual(1001 * S);
        marks.clear_until(1000 * S);
        assert_eq!(marks.clip_start(1000 * S, &rules()), 955 * S);
        assert_eq!(marks.pin(&rules()), Some(989 * S));
    }

    #[test]
    fn a_mark_just_before_the_key_still_gives_a_usual_clip() {
        let mut marks = Marks::default();
        marks.add_manual(995 * S);
        assert_eq!(marks.clip_start(1000 * S, &rules()), 955 * S);
    }

    #[test]
    fn a_mark_is_forgotten_after_half_an_hour() {
        let mut marks = Marks::default();
        assert!(!marks.is_forgotten(i64::MAX / 2, &rules()));
        marks.add_manual(0);
        assert!(!marks.is_forgotten(1799 * S, &rules()));
        assert!(marks.is_forgotten(1801 * S, &rules()));
    }

    #[test]
    fn a_forgotten_mark_reaches_the_kills_that_came_after_it() {
        let mut marks = Marks::default();
        marks.hold_until(5 * S);
        assert_eq!(marks.end(&rules()), None);
        marks.add_manual(100 * S);
        assert_eq!(marks.end(&rules()), Some(145 * S));
        marks.hold_until(190 * S);
        marks.hold_until(170 * S);
        assert_eq!(marks.end(&rules()), Some(190 * S));
        marks.clear_until(200 * S);
        marks.add_manual(300 * S);
        assert_eq!(marks.end(&rules()), Some(345 * S));
    }

    #[test]
    fn a_streak_grows_within_a_round_and_restarts_in_the_next() {
        let mut streak = None;
        for (at, in_round) in [(100, 1), (105, 2), (110, 3)] {
            streak = Some(Streak::grow(streak, at * S, in_round, &rules()));
        }
        assert_eq!(streak, Some(Streak { from: 88 * S, last: 110 * S, kills: 3 }));
        assert_eq!(Streak::grow(streak, 200 * S, 1, &rules()).from, 188 * S);
    }

    #[test]
    fn a_kill_after_the_key_leaves_the_streak_unsaved() {
        let streak = Streak { from: 88 * S, last: 110 * S, kills: 4 };
        assert!(streak.is_inside(80 * S, 110 * S));
        assert!(!streak.is_inside(80 * S, 109 * S));
        assert!(!streak.is_inside(90 * S, 120 * S));
    }
}
