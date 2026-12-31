//! An offer as the driver sees it, read out of the text on the screen.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    pub pay_cents: u32,
    pub miles: f64,
    pub minutes: u32,
    pub pickup: String,
    pub dropoff: String,
}

/// What the driver counts as worth taking.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Terms {
    pub cost_per_mile: f64,
    pub want_per_mile: f64,
    pub want_per_hour: f64,
}

impl Default for Terms {
    fn default() -> Self {
        Self {
            cost_per_mile: 0.30,
            want_per_mile: 1.50,
            want_per_hour: 20.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Good,
    Fair,
    Poor,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Worth {
    pub net: f64,
    pub per_mile: f64,
    /// After the cost of the miles.
    pub per_hour: f64,
    pub verdict: Verdict,
}

impl Offer {
    pub fn worth(&self, terms: &Terms) -> Worth {
        let pay = f64::from(self.pay_cents) / 100.0;
        let net = pay - self.miles * terms.cost_per_mile;
        let per_mile = pay / self.miles.max(0.1);
        let per_hour = net * 60.0 / f64::from(self.minutes.max(1));
        let verdict = match (
            per_mile >= terms.want_per_mile,
            per_hour >= terms.want_per_hour,
        ) {
            (true, true) => Verdict::Good,
            (false, false) => Verdict::Poor,
            _ => Verdict::Fair,
        };
        Worth {
            net,
            per_mile,
            per_hour,
            verdict,
        }
    }
}

static MONEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\$\s?(\d{1,3})[.,](\d{2})\b").unwrap());
static MILES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,3}(?:[.,]\d{1,2})?)\s?mi(?:les?)?\b").unwrap());
static HOURS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,2})\s?(?:hrs?|hours?|h)\b").unwrap());
static MINUTES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,3})\s?min(?:ute)?s?\b").unwrap());

/// Lines on an offer card that are neither a place nor a number.
const CHROME: [&str; 15] = [
    "accept",
    "match",
    "decline",
    "delivery",
    "deliver",
    "exclusive",
    "includes",
    "total",
    "verified",
    "uber",
    "pickup",
    "dropoff",
    "drop-off",
    "tip",
    "guaranteed",
];

/// Lines `session::glance` and the app's own offer card write, whole or cut short.
static OWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(Good|Fair|Poor): ?-?\$|\$[\d.,]+ for [\d.,]+ ?mi|(?i:after car c)|^Note: |\d+ min (to|past) \d+:\d\d [AP]M").unwrap()
});

fn number(re: &Regex, line: &str) -> Option<f64> {
    re.captures(line)?[1].replace(',', ".").parse().ok()
}

fn minutes(line: &str) -> Option<u32> {
    let (h, m) = (number(&HOURS, line), number(&MINUTES, line));
    (h.is_some() || m.is_some()).then(|| (h.unwrap_or(0.0) * 60.0 + m.unwrap_or(0.0)) as u32)
}

fn is_place(line: &str) -> bool {
    let low = line.to_lowercase();
    let letters = line.chars().filter(|c| c.is_alphabetic()).count();
    letters >= 3 && !CHROME.iter().any(|w| low.starts_with(w)) && !MONEY.is_match(line)
}

/// Reads the lines of a screen, top to bottom. `None` unless a price, a
/// distance and a time are all there, so an ordinary screen yields nothing.
pub fn read(lines: &[&str]) -> Option<Offer> {
    let (at, pay_cents) = lines.iter().enumerate().find_map(|(i, l)| {
        let c = MONEY
            .captures(l)
            .filter(|_| !l.trim_start().starts_with('+'))?;
        Some((
            i,
            c[1].parse::<u32>().ok()? * 100 + c[2].parse::<u32>().ok()?,
        ))
    })?;
    let mut legs: Vec<(usize, f64, u32)> = Vec::new();
    let mut waiting: Option<(usize, u32)> = None;
    for (i, line) in lines.iter().enumerate().skip(at + 1) {
        match (number(&MILES, line), minutes(line)) {
            (Some(mi), Some(min)) => legs.push((i, mi, min)),
            (None, Some(min)) => waiting = Some((i, min)),
            (Some(mi), None) => {
                if let Some((j, min)) = waiting.take()
                    && i - j <= 1
                {
                    legs.push((i, mi, min));
                }
            }
            (None, None) => {}
        }
    }
    let total = legs
        .iter()
        .find(|(i, ..)| lines[*i].to_lowercase().contains("total"));
    let (miles, mins) = match total {
        Some(&(_, mi, min)) => (mi, min),
        None => (
            legs.iter().map(|l| l.1).sum(),
            legs.iter().map(|l| l.2).sum(),
        ),
    };
    if pay_cents == 0 || miles <= 0.0 || mins == 0 {
        return None;
    }
    let first = legs.first()?.0;
    let mut places: Vec<String> = Vec::new();
    for l in lines[first + 1..].iter().map(|l| l.trim()) {
        if !is_place(l) || number(&MILES, l).is_some() || minutes(l).is_some() {
            continue;
        }
        match places.last_mut() {
            // An address too long for its line.
            Some(last) if last.ends_with([',', '&']) => *last = format!("{last} {l}"),
            _ => places.push(l.to_owned()),
        }
    }
    let mut places = places.into_iter();
    Some(Offer {
        pay_cents,
        miles,
        minutes: mins,
        pickup: places.next().unwrap_or_default(),
        dropoff: places.next().unwrap_or_default(),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Nothing,
    New(Offer),
    /// The offer last told is off the screen, and its verdict must go with it.
    Gone,
}

/// Says an offer once, and only after two reads in a row agree: a card sliding
/// in is read half-drawn.
#[derive(Default)]
pub struct Watcher {
    last: Option<Offer>,
    told: Option<(Offer, i64)>,
    showing: bool,
}

const SAME_OFFER_MS: i64 = 180_000;

impl Watcher {
    pub fn see(&mut self, lines: &[&str], now_ms: i64) -> Said {
        // A driver who shares the whole screen shares our notices too.
        let theirs: Vec<&str> = lines.iter().copied().filter(|l| !OWN.is_match(l)).collect();
        let covered = theirs.len() < lines.len();
        let seen = read(&theirs);
        let steady = seen == self.last;
        self.last = seen;
        let told = self
            .told
            .as_mut()
            .filter(|(_, at)| now_ms - *at < SAME_OFFER_MS);
        match (&self.last, told) {
            (Some(now), Some((told, at))) if now == told => {
                *at = now_ms;
                self.showing = true;
                Said::Nothing
            }
            (Some(now), _) if steady => {
                self.told = Some((now.clone(), now_ms));
                self.showing = true;
                Said::New(now.clone())
            }
            (now, _) if self.showing && !covered && (steady || now.is_some()) => {
                self.showing = false;
                Said::Gone
            }
            _ => Said::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Written by hand after the general shape of an offer card, not captured
    // from Uber's app: real screens must join these before a release.
    const DELIVERY: [&str; 8] = [
        "Delivery",
        "$7.43",
        "Includes expected tip",
        "22 min (5.4 mi) total",
        "Torchy's Tacos (Westheimer)",
        "Kirby Dr & Richmond Ave, Houston",
        "Accept",
        "X",
    ];

    #[test]
    fn a_delivery_card_is_read() {
        let want = Offer {
            pay_cents: 743,
            miles: 5.4,
            minutes: 22,
            pickup: "Torchy's Tacos (Westheimer)".into(),
            dropoff: "Kirby Dr & Richmond Ave, Houston".into(),
        };
        assert_eq!(read(&DELIVERY), Some(want));
    }

    #[test]
    fn two_legs_are_added_up() {
        let card = [
            "UberX",
            "$14.20",
            "+$2.00 included",
            "5 mins (1.2 mi) away",
            "Main St, Houston",
            "1 hr 8 mins (31.5 mi) trip",
            "Hobby Airport",
            "Match",
        ];
        let o = read(&card).unwrap();
        assert_eq!((o.pay_cents, o.minutes), (1420, 73));
        assert!((o.miles - 32.7).abs() < 1e-9);
        assert_eq!(
            (o.pickup.as_str(), o.dropoff.as_str()),
            ("Main St, Houston", "Hobby Airport")
        );
    }

    #[test]
    fn an_address_on_two_lines_is_one_address() {
        let o = read(&[
            "$6.00",
            "12 min (3 mi)",
            "Whataburger",
            "Montrose Blvd &",
            "W Alabama St,",
            "Houston",
        ])
        .unwrap();
        assert_eq!(o.dropoff, "Montrose Blvd & W Alabama St, Houston");
    }

    #[test]
    fn a_time_and_distance_on_two_lines_still_count() {
        let o = read(&["$6.00", "12 min", "3 mi", "Whataburger"]).unwrap();
        assert_eq!(
            (o.miles, o.minutes, o.pickup.as_str()),
            (3.0, 12, "Whataburger")
        );
    }

    #[test]
    fn other_screens_are_not_offers() {
        for screen in [
            &["Today", "$143.20", "6 trips"][..],
            &["22 min (5.4 mi)", "Turn left"],
            &["Your balance", "$12.00", "Arrives in 5 min"],
            &["$0.00", "5 min (1 mi)"],
            &[],
        ] {
            assert_eq!(read(screen), None, "{screen:?}");
        }
    }

    #[test]
    fn worth_counts_the_miles() {
        let terms = Terms::default();
        let offer = |pay_cents, miles, minutes| Offer {
            pay_cents,
            miles,
            minutes,
            ..Offer::default()
        };
        let w = offer(1000, 4.0, 20).worth(&terms);
        assert!(
            (w.net - 8.8).abs() < 1e-9
                && (w.per_mile - 2.5).abs() < 1e-9
                && (w.per_hour - 26.4).abs() < 1e-9
        );
        assert_eq!(w.verdict, Verdict::Good);
        assert_eq!(offer(300, 6.0, 30).worth(&terms).verdict, Verdict::Poor);
        assert_eq!(offer(900, 7.0, 10).worth(&terms).verdict, Verdict::Fair);
    }

    #[test]
    fn an_offer_is_told_once_and_only_when_steady() {
        let mut w = Watcher::default();
        let offer = read(&DELIVERY).unwrap();
        assert_eq!(w.see(&DELIVERY[..5], 0), Said::Nothing);
        assert_eq!(w.see(&DELIVERY, 700), Said::Nothing);
        assert_eq!(w.see(&DELIVERY, 1400), Said::New(offer.clone()));
        assert_eq!(w.see(&DELIVERY, 2100), Said::Nothing);
        w.see(&["Home"], 2800);
        w.see(&["Home"], 3500);
        w.see(&DELIVERY, 4200);
        assert_eq!(w.see(&DELIVERY, 4900), Said::Nothing, "the same card again");
        w.see(&["Home"], 5600);
        w.see(&DELIVERY, 400_000);
        assert_eq!(
            w.see(&DELIVERY, 400_700),
            Said::New(offer),
            "much later it is a new one"
        );
    }

    #[test]
    fn a_verdict_never_outlives_its_card() {
        let mut w = Watcher::default();
        w.see(&DELIVERY, 0);
        w.see(&DELIVERY, 700);
        let next = ["Delivery", "$4.25", "18 min (4.1 mi) total", "Tacos"];
        assert_eq!(
            w.see(&next, 1400),
            Said::Gone,
            "at once when another offer is up"
        );
        assert_eq!(w.see(&next, 2100), Said::New(read(&next).unwrap()));
        assert_eq!(
            w.see(&["Home"], 2800),
            Said::Nothing,
            "one odd read is not enough"
        );
        assert_eq!(w.see(&["Home"], 3500), Said::Gone);
        assert_eq!(w.see(&["Home"], 4200), Said::Nothing);
    }

    #[test]
    fn our_own_notice_is_neither_an_offer_nor_the_end_of_one() {
        let mut w = Watcher::default();
        let own = [
            "15 min to 11:00 AM. Good:",
            "Note: Breakfast ends, 5 mi and 10 min lost",
            "Good: $1.38/mi, $16/h",
            "$7.43 for 5.4 mi and 22 min, $5.81 after c...",
        ];
        for t in 0..4 {
            assert_eq!(w.see(&own, t * 700), Said::Nothing);
        }
        w.see(&DELIVERY, 3500);
        assert!(matches!(w.see(&DELIVERY, 4200), Said::New(_)));
        for t in 0..4 {
            assert_eq!(
                w.see(&own, 4900 + t * 700),
                Said::Nothing,
                "the notice covers the card"
            );
        }
    }
}
