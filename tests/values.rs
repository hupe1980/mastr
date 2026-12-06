//! Property tests: every value the generators produce displays as the text it was parsed
//! from. No dependency: a xorshift generator.
#![allow(clippy::unwrap_used)]

use mastr::{Code, Date, DateTime, Decimal, MastrNumber};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn digits(&mut self, n: usize) -> String {
        (0..n).map(|_| char::from(b'0' + self.below(10) as u8)).collect()
    }
    fn letters(&mut self, n: usize) -> String {
        (0..n).map(|_| char::from(b'A' + self.below(26) as u8)).collect()
    }
}

const N: usize = 20_000;

#[test]
fn mastr_numbers_round_trip() {
    let mut rng = Rng(1);
    for _ in 0..N {
        let mut s = rng.letters(3) + &rng.digits(12);
        if rng.below(2) == 0 {
            s += &rng.letters(2);
        }
        let n: MastrNumber = s.parse().unwrap();
        assert_eq!(n.to_string(), s);
        assert_eq!(n.without_role().to_string(), s[..15]);
    }
}

#[test]
fn check_digits_are_right_exactly_once_in_ten() {
    let mut rng = Rng(2);
    let base = rng.letters(3) + &rng.digits(11);
    let valid = (0..10)
        .filter(|d| format!("{base}{d}").parse::<MastrNumber>().unwrap().has_valid_check_digit())
        .count();
    assert_eq!(valid, 1);
}

#[test]
fn decimals_round_trip_in_canonical_form() {
    let mut rng = Rng(3);
    for _ in 0..N {
        let int = {
            let n = 1 + rng.below(9) as usize;
            let d = rng.digits(n);
            let trimmed = d.trim_start_matches('0');
            if trimmed.is_empty() { "0".to_string() } else { trimmed.to_string() }
        };
        let n = rng.below(8) as usize;
        let frac = rng.digits(n);
        let mut s = if frac.is_empty() { int } else { format!("{int}.{frac}") };
        let zero = s.bytes().all(|b| b == b'0' || b == b'.');
        if rng.below(2) == 0 && !zero {
            s.insert(0, '-');
        }
        let d: Decimal = s.parse().unwrap();
        assert_eq!(d.to_string(), s);
        assert!(
            (d.to_f64() - s.parse::<f64>().unwrap()).abs() <= f64::EPSILON * s.parse::<f64>().unwrap().abs()
        );
    }
}

#[test]
fn dates_and_timestamps_round_trip() {
    let mut rng = Rng(4);
    for _ in 0..N {
        let (y, m) = (1 + rng.below(9999) as u16, 1 + rng.below(12) as u8);
        let d = 1 + rng.below(28) as u8;
        let date = Date::new(y, m, d).unwrap();
        let s = format!("{y:04}-{m:02}-{d:02}");
        assert_eq!(s.parse::<Date>().unwrap(), date);
        assert_eq!(date.to_string(), s);
        let n = rng.below(8) as usize;
        let frac = rng.digits(n);
        let t = format!(
            "{s}T{:02}:{:02}:{:02}{}",
            rng.below(24),
            rng.below(60),
            rng.below(60),
            if frac.is_empty() { String::new() } else { format!(".{frac}") }
        );
        assert_eq!(t.parse::<DateTime>().unwrap().to_string(), t);
    }
}

#[test]
fn codes_round_trip() {
    let mut rng = Rng(5);
    for _ in 0..N {
        let c = Code(rng.next() as u32);
        assert_eq!(c.to_string().parse::<Code>().unwrap(), c);
    }
}
