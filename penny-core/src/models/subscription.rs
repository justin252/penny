use chrono::NaiveDate;
use rust_decimal::Decimal;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frequency {
    Weekly,
    Monthly,
    Yearly,
}

impl Frequency {
    pub fn typical_days(&self) -> i64 {
        match self {
            Frequency::Weekly => 7,
            Frequency::Monthly => 30,
            Frequency::Yearly => 365,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Frequency::Weekly => "weekly",
            Frequency::Monthly => "monthly",
            Frequency::Yearly => "yearly",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "weekly" => Some(Frequency::Weekly),
            "monthly" => Some(Frequency::Monthly),
            "yearly" => Some(Frequency::Yearly),
            _ => None,
        }
    }
}

impl std::fmt::Display for Frequency {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriptionStatus {
    Active,
    PossiblyCancelled,
}

impl SubscriptionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            SubscriptionStatus::Active => "active",
            SubscriptionStatus::PossiblyCancelled => "possibly_cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "active" => Some(SubscriptionStatus::Active),
            "possibly_cancelled" => Some(SubscriptionStatus::PossiblyCancelled),
            _ => None,
        }
    }
}

impl std::fmt::Display for SubscriptionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A detected recurring charge pattern.
#[derive(Debug, Clone)]
pub struct RecurringPattern {
    pub merchant: String,
    pub amount: Decimal,
    pub frequency: Frequency,
    pub last_seen: NaiveDate,
    pub next_expected: Option<NaiveDate>,
    pub confidence: f64,
}

/// A subscription stored in the database.
#[derive(Debug)]
pub struct Subscription {
    pub id: i64,
    pub merchant: String,
    pub category_id: Option<i64>,
    pub amount: Decimal,
    pub frequency: Frequency,
    pub last_seen: NaiveDate,
    pub next_expected: Option<NaiveDate>,
    pub status: SubscriptionStatus,
    pub confidence: f64,
}
