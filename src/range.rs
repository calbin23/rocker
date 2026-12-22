//! Hand ranges: a weight in `[0, 1]` for each of the 1326 combos.

use crate::cards::*;

#[derive(Clone, PartialEq)]
pub struct Range {
    pub weights: Box<[f32; NUM_COMBOS]>,
}

impl std::fmt::Debug for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Range({self})")
    }
}

impl Range {
    pub fn empty() -> Self {
        Range { weights: Box::new([0.0; NUM_COMBOS]) }
    }

    pub fn full() -> Self {
        Range { weights: Box::new([1.0; NUM_COMBOS]) }
    }

    pub fn set_class(&mut self, class: u8, weight: f32) {
        for (w, &c) in self.weights.iter_mut().zip(&COMBO_CLASS) {
            if c == class {
                *w = weight;
            }
        }
    }

    /// Average weight of a class over its combos.
    pub fn class_weight(&self, class: u8) -> f32 {
        let sum: f32 = self.weights.iter().zip(&COMBO_CLASS).filter(|(_, c)| **c == class).map(|(w, _)| w).sum();
        sum / class_combos(class) as f32
    }

    /// Total weight in combos (1326 for the full range).
    pub fn combos(&self) -> f32 {
        self.weights.iter().sum()
    }

    /// Parses comma-separated terms, each optionally followed by `:weight`:
    /// `AA`, `AKs`, `AK`, `77+`, `ATs+`, `99-66`, `A5s-A2s`, `JTs-87s`, `AhKh`, `random`.
    /// A later term overrides an earlier one.
    pub fn parse(text: &str) -> Result<Range, String> {
        let mut range = Range::empty();
        for term in text.split([',', ' ', '\n', '\t', ';']).filter(|t| !t.is_empty()) {
            let (hands, weight) = match term.split_once(':') {
                Some((h, w)) => {
                    let w: f32 = w.parse().map_err(|_| format!("'{term}': bad weight"))?;
                    if !(0.0..=1.0).contains(&w) {
                        return Err(format!("'{term}': weight must be between 0 and 1"));
                    }
                    (h, w)
                }
                None => (term, 1.0),
            };
            range.add_term(hands, weight).map_err(|e| format!("range term '{term}': {e}"))?;
        }
        Ok(range)
    }

    fn add_term(&mut self, hands: &str, weight: f32) -> Result<(), String> {
        if matches!(hands.to_ascii_lowercase().as_str(), "random" | "any" | "*" | "100%") {
            self.weights.fill(weight);
            return Ok(());
        }
        if let Some((from, to)) = hands.split_once('-') {
            let (a, b) = (HandShape::parse(from)?, HandShape::parse(to)?);
            if a.kind != b.kind {
                return Err("both ends of a dash range must be of the same type".into());
            }
            let (top, bottom) = if (a.hi, a.lo) >= (b.hi, b.lo) { (a, b) } else { (b, a) };
            if top.hi == bottom.hi && !top.is_pair() {
                (bottom.lo..=top.lo).for_each(|lo| self.set_shape(HandShape { lo, ..top }, weight));
            } else if top.hi - top.lo == bottom.hi - bottom.lo {
                for d in 0..=top.hi - bottom.hi {
                    self.set_shape(HandShape { hi: bottom.hi + d, lo: bottom.lo + d, ..top }, weight);
                }
            } else {
                return Err("a dash range must share the high card or the gap".into());
            }
            return Ok(());
        }
        if let Some(base) = hands.strip_suffix('+') {
            let shape = HandShape::parse(base)?;
            if shape.is_pair() {
                (shape.hi..13).for_each(|r| self.set_shape(HandShape { hi: r, lo: r, ..shape }, weight));
            } else {
                (shape.lo..shape.hi).for_each(|lo| self.set_shape(HandShape { lo, ..shape }, weight));
            }
            return Ok(());
        }
        if hands.len() == 4 {
            let cards = parse_cards(hands)?;
            self.weights[combo_index(cards[0], cards[1])] = weight;
            return Ok(());
        }
        self.set_shape(HandShape::parse(hands)?, weight);
        Ok(())
    }

    fn set_shape(&mut self, s: HandShape, weight: f32) {
        if s.kind != Kind::Offsuit && !s.is_pair() {
            self.set_class(class_index(s.hi, s.lo, true), weight);
        }
        if s.kind != Kind::Suited {
            self.set_class(class_index(s.hi, s.lo, false), weight);
        }
    }
}

/// Prints classes whose combos share one weight as `AKs` / `AKs:0.5`, others combo by combo.
impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut terms = Vec::new();
        let term = |name: String, w: f32| if w >= 0.9995 { name } else { format!("{name}:{w:.3}") };
        for hi in (0..13).rev() {
            for (lo, suited) in std::iter::once((hi, false))
                .chain((0..hi).rev().map(|l| (l, true)))
                .chain((0..hi).rev().map(|l| (l, false)))
            {
                let class = class_index(hi, lo, suited);
                let members: Vec<usize> = (0..NUM_COMBOS).filter(|&i| COMBO_CLASS[i] == class).collect();
                let first = self.weights[members[0]];
                if members.iter().all(|&i| (self.weights[i] - first).abs() < 5e-4) {
                    if first >= 5e-4 {
                        terms.push(term(class_name(class), first));
                    }
                } else {
                    for i in members.into_iter().filter(|&i| self.weights[i] >= 5e-4) {
                        terms.push(term(combo_name(i), self.weights[i]));
                    }
                }
            }
        }
        write!(f, "{}", terms.join(","))
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Suited,
    Offsuit,
    Both,
}

#[derive(Clone, Copy)]
struct HandShape {
    hi: u8,
    lo: u8,
    kind: Kind,
}

impl HandShape {
    fn is_pair(&self) -> bool {
        self.hi == self.lo
    }

    fn parse(s: &str) -> Result<Self, String> {
        let b = s.as_bytes();
        if !(2..=3).contains(&b.len()) {
            return Err(format!("cannot read '{s}'"));
        }
        let rank = |c: u8| parse_rank(c).ok_or_else(|| format!("unknown rank '{}'", c as char));
        let (r1, r2) = (rank(b[0])?, rank(b[1])?);
        let kind = match b.get(2).map(u8::to_ascii_lowercase) {
            None => Kind::Both,
            Some(b's') if r1 != r2 => Kind::Suited,
            Some(b'o') if r1 != r2 => Kind::Offsuit,
            _ => return Err(format!("cannot read '{s}'")),
        };
        Ok(HandShape { hi: r1.max(r2), lo: r1.min(r2), kind })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combos(s: &str) -> f32 {
        Range::parse(s).unwrap().combos()
    }

    #[test]
    fn combo_counts() {
        assert_eq!(combos("AA"), 6.0);
        assert_eq!(combos("AKs"), 4.0);
        assert_eq!(combos("AKo"), 12.0);
        assert_eq!(combos("AK"), 16.0);
        assert_eq!(combos("22+"), 78.0);
        assert_eq!(combos("ATs+"), 16.0);
        assert_eq!(combos("99-66"), 24.0);
        assert_eq!(combos("A5s-A2s"), 16.0);
        assert_eq!(combos("JTs-87s"), 16.0);
        assert_eq!(combos("AhKh, QsQd"), 2.0);
        assert_eq!(combos("random"), 1326.0);
        assert_eq!(combos("random, 72o:0"), 1314.0);
        assert!((combos("QQ:0.5") - 3.0).abs() < 1e-6);
    }

    #[test]
    fn errors_are_reported() {
        for bad in ["AXs", "AAs", "77-A5s", "AK:2", "A", "AKQ", "AhAh"] {
            assert!(Range::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn display_round_trips() {
        let r = Range::parse("QQ+,AKs:0.25,T9s,AhQh:0.5,72o:0.125").unwrap();
        let again = Range::parse(&r.to_string()).unwrap();
        for i in 0..NUM_COMBOS {
            assert!((r.weights[i] - again.weights[i]).abs() < 1e-3);
        }
    }
}
