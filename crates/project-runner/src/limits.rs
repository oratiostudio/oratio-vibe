//! The limits of one job: tokens, estimated dollars, turns and minutes of agent time. They cover the
//! whole job, over every attempt and fix turn. [`crate::supervise`] enforces them.
//!
//! All dollar figures are estimates, never a bill. Tokens are those of `CostFigure.tokens`: cache reads
//! are not counted.

use crate::adapter::Tokens;
use project_core::prices::PriceTable;
use serde::Deserialize;
use std::time::Duration;

/// A week.
pub(crate) const MAX_MINUTES: u64 = 7 * 24 * 60;
const MAX_USD: f64 = 1_000_000.0;
/// The smallest dollar amount that can be handed to an agent's own limit.
const CENT: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub tokens: u64,
    /// Millionths of a dollar.
    pub usd_micros: u64,
    pub turns: u64,
    pub minutes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            tokens: 2_000_000,
            usd_micros: 10_000_000,
            turns: 100,
            minutes: 60,
        }
    }
}

/// `limits` as written in `runner.json`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawLimits {
    tokens: Option<u64>,
    usd: Option<f64>,
    turns: Option<u64>,
    minutes: Option<u64>,
}

impl RawLimits {
    /// `None` when a value is out of range. There is no way to turn a limit off.
    pub(crate) fn checked(&self) -> Option<Limits> {
        let d = Limits::default();
        let usd_micros = match self.usd {
            None => d.usd_micros,
            Some(u) if u.is_finite() && (0.01..=MAX_USD).contains(&u) => micros(u),
            Some(_) => return None,
        };
        let l = Limits {
            tokens: self.tokens.unwrap_or(d.tokens),
            usd_micros,
            turns: self.turns.unwrap_or(d.turns),
            minutes: self.minutes.unwrap_or(d.minutes),
        };
        (l.tokens > 0 && l.turns > 0 && (1..=MAX_MINUTES).contains(&l.minutes)).then_some(l)
    }
}

pub(crate) fn micros(usd: f64) -> u64 {
    // A cast of a float saturates, and turns NaN into 0.
    (usd * 1e6).round() as u64
}

/// What a job has used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Spent {
    pub tokens: Tokens,
    pub turns: u64,
    pub duration: Duration,
    /// What the turns were charged: for each, the higher of the agent tool's own estimate and its
    /// tokens at the price table of the time.
    pub charged_usd_micros: u64,
    /// Agent turns that ended, or are still running, without such an estimate.
    pub unpriced_turns: i64,
}

impl Spent {
    /// The estimated dollars: the higher of the turns' charges and all the tokens at the owner's price
    /// table. `None` when a turn has no figure and there is no table to price it with.
    pub fn usd_micros(&self, prices: Option<&PriceTable>) -> Option<u64> {
        match prices {
            Some(p) => Some(
                self.charged_usd_micros
                    .max(micros(self.tokens.estimate_usd(p))),
            ),
            None => (self.unpriced_turns == 0).then_some(self.charged_usd_micros),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Tokens,
    Dollars,
    Turns,
    Minutes,
    /// An earlier turn's cost is unknown, so the dollar limit cannot be checked. A price table in the
    /// app settles it. Also a turn of an adapter without live usage that ended without reporting any.
    UnknownCost,
}

/// What is left for the next turn of a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Remaining {
    pub usd_micros: u64,
    pub time: Duration,
}

impl Limits {
    fn time(&self) -> Duration {
        Duration::from_secs(self.minutes.saturating_mul(60))
    }

    /// Whether another turn may start, and with how much.
    pub fn remaining(
        &self,
        spent: &Spent,
        prices: Option<&PriceTable>,
    ) -> Result<Remaining, Limit> {
        if spent.tokens.billable() >= self.tokens {
            return Err(Limit::Tokens);
        }
        if spent.turns >= self.turns {
            return Err(Limit::Turns);
        }
        let time = self.time().saturating_sub(spent.duration);
        if time < Duration::from_secs(1) {
            return Err(Limit::Minutes);
        }
        let usd = spent.usd_micros(prices).ok_or(Limit::UnknownCost)?;
        let usd_micros = self.usd_micros.saturating_sub(usd);
        if usd_micros < CENT {
            return Err(Limit::Dollars);
        }
        Ok(Remaining { usd_micros, time })
    }

    /// The first limit that `spent` has gone past. Dollars that are unknown are not judged here: the
    /// next turn is refused for them.
    pub fn exceeded(&self, spent: &Spent, prices: Option<&PriceTable>) -> Option<Limit> {
        if spent.tokens.billable() > self.tokens {
            Some(Limit::Tokens)
        } else if spent.turns > self.turns {
            Some(Limit::Turns)
        } else if spent.duration > self.time() {
            Some(Limit::Minutes)
        } else if spent
            .usd_micros(prices)
            .is_some_and(|u| u > self.usd_micros)
        {
            Some(Limit::Dollars)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const L: Limits = Limits {
        tokens: 100,
        usd_micros: 1_000_000,
        turns: 3,
        minutes: 1,
    };

    fn price(per_million_tokens: f64) -> PriceTable {
        PriceTable {
            per_million_tokens,
            ..Default::default()
        }
    }

    fn tokens(input: u64) -> Spent {
        Spent {
            tokens: Tokens {
                input,
                cache_read: 1_000_000,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn a_limit_reached_allows_no_further_turn_and_passed_is_exceeded() {
        let none = Spent::default();
        assert_eq!(
            L.remaining(&none, None),
            Ok(Remaining {
                usd_micros: 1_000_000,
                time: Duration::from_secs(60)
            })
        );
        assert_eq!(L.exceeded(&none, None), None);
        let at: [(Spent, Limit); 4] = [
            (tokens(100), Limit::Tokens),
            (Spent { turns: 3, ..none }, Limit::Turns),
            (
                Spent {
                    duration: Duration::from_secs(60),
                    ..none
                },
                Limit::Minutes,
            ),
            (
                Spent {
                    charged_usd_micros: 1_000_000,
                    ..none
                },
                Limit::Dollars,
            ),
        ];
        for (spent, limit) in at {
            assert_eq!(L.remaining(&spent, None), Err(limit));
            assert_eq!(L.exceeded(&spent, None), None, "{limit:?} is only reached");
        }
        assert_eq!(L.exceeded(&tokens(101), None), Some(Limit::Tokens));
    }

    #[test]
    fn dollars_take_the_higher_figure_and_unknown_is_not_zero() {
        let mut s = tokens(50);
        s.charged_usd_micros = 10;
        // 50 tokens at 1000 dollars a million.
        assert_eq!(s.usd_micros(Some(&price(1000.0))), Some(50_000));
        assert_eq!(s.usd_micros(Some(&price(0.0))), Some(10));
        assert_eq!(s.usd_micros(None), Some(10));
        s.unpriced_turns = 1;
        assert_eq!(s.usd_micros(None), None);
        assert_eq!(L.remaining(&s, None), Err(Limit::UnknownCost));
        assert!(L.remaining(&s, Some(&price(1.0))).is_ok());
        assert_eq!(
            L.exceeded(&s, Some(&price(100_000.0))),
            Some(Limit::Dollars)
        );
    }
}
