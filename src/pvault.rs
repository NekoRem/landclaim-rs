pub const ERR_VERSION_MISMATCH: i32 = 2;
pub const ERR_INSUFFICIENT_FUNDS: i32 = 7;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Currency {
    pub name: String,
    pub plural: String,
    pub symbol: String,
    pub fraction_digits: u32,
}

impl Currency {
    #[must_use]
    pub fn format(&self, minor: i64) -> String {
        format!(
            "{}{}",
            self.symbol,
            format_amount(minor, self.fraction_digits)
        )
    }
}

#[must_use]
pub fn format_amount(minor: i64, fraction_digits: u32) -> String {
    let digits = fraction_digits.min(18);
    let amount = i128::from(minor);
    let sign = if amount < 0 { "-" } else { "" };
    let magnitude = amount.unsigned_abs();
    if digits == 0 {
        return format!("{sign}{magnitude}");
    }
    let scale = 10u128.pow(digits);
    format!(
        "{sign}{}.{:0>width$}",
        magnitude / scale,
        magnitude % scale,
        width = digits as usize
    )
}

#[must_use]
pub fn total_price(amount: i64, unit_price: i64) -> Option<i64> {
    amount.checked_mul(unit_price)
}

#[must_use]
pub fn can_sell(amount: i64, accrued: i64, used: i64) -> bool {
    amount >= 0 && accrued.saturating_sub(used) >= amount
}

#[must_use]
pub fn uuid_bytes(high: u64, low: u64) -> [u8; 16] {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&high.to_be_bytes());
    bytes[8..].copy_from_slice(&low.to_be_bytes());
    bytes
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Unreachable,
    Rejected,
    Error {
        code: i32,
        message: String,
        balance: i64,
    },
    Balance {
        amount: i64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    NotAvailable,
    Rejected,
    VersionMismatch,
    InsufficientFunds { balance: i64 },
    Other { message: String },
}

pub fn classify(reply: Reply) -> Result<i64, Failure> {
    match reply {
        Reply::Balance { amount } => Ok(amount),
        Reply::Unreachable => Err(Failure::NotAvailable),
        Reply::Rejected => Err(Failure::Rejected),
        Reply::Error {
            code,
            message,
            balance,
        } => Err(match code {
            ERR_INSUFFICIENT_FUNDS => Failure::InsufficientFunds { balance },
            ERR_VERSION_MISMATCH => Failure::VersionMismatch,
            _ => Failure::Other { message },
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn total_price_multiplies_and_guards_overflow() {
        assert_eq!(total_price(10, 100), Some(1000));
        assert_eq!(total_price(0, 100), Some(0));
        assert_eq!(total_price(1, 0), Some(0));
        assert_eq!(total_price(10_000, 100), Some(1_000_000));
        assert_eq!(total_price(i64::MAX, 2), None);
        assert_eq!(total_price(i64::MAX, i64::MAX), None);
    }

    #[test]
    fn can_sell_requires_unspent_blocks() {
        assert!(can_sell(100, 200, 100));
        assert!(can_sell(50, 200, 100));
        assert!(!can_sell(101, 200, 100));
        assert!(!can_sell(1, 100, 100));
        assert!(!can_sell(1, 0, 0));
        assert!(!can_sell(-5, 200, 0));
        assert!(!can_sell(1, 50, 100));
    }

    #[test]
    fn uuid_bytes_is_big_endian_high_then_low() {
        let bytes = uuid_bytes(0x0011_2233_4455_6677, 0x8899_aabb_ccdd_eeff);
        assert_eq!(
            bytes,
            [
                0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
                0xee, 0xff,
            ]
        );
        assert_eq!(uuid_bytes(1, 2)[..8], [0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(uuid_bytes(1, 2)[8..], [0, 0, 0, 0, 0, 0, 0, 2]);
    }

    #[test]
    fn format_amount_mirrors_pvault() {
        assert_eq!(format_amount(1205, 2), "12.05");
        assert_eq!(format_amount(5, 2), "0.05");
        assert_eq!(format_amount(100, 2), "1.00");
        assert_eq!(format_amount(12, 0), "12");
        assert_eq!(format_amount(-1250, 2), "-12.50");
    }

    #[test]
    fn currency_format_prefixes_symbol() {
        let cur = Currency {
            name: "Dollar".into(),
            plural: "Dollars".into(),
            symbol: "$".into(),
            fraction_digits: 2,
        };
        assert_eq!(cur.format(1000), "$10.00");
        assert_eq!(cur.format(5), "$0.05");
    }

    #[test]
    fn classify_maps_every_reply() {
        assert_eq!(classify(Reply::Unreachable), Err(Failure::NotAvailable));
        assert_eq!(classify(Reply::Rejected), Err(Failure::Rejected));
        assert_eq!(classify(Reply::Balance { amount: 42 }), Ok(42));
        assert_eq!(
            classify(Reply::Error {
                code: ERR_INSUFFICIENT_FUNDS,
                message: "too poor".into(),
                balance: 30,
            }),
            Err(Failure::InsufficientFunds { balance: 30 })
        );
        assert_eq!(
            classify(Reply::Error {
                code: ERR_VERSION_MISMATCH,
                message: "nope".into(),
                balance: 0,
            }),
            Err(Failure::VersionMismatch)
        );
        assert_eq!(
            classify(Reply::Error {
                code: 11,
                message: "disk full".into(),
                balance: 0,
            }),
            Err(Failure::Other {
                message: "disk full".into()
            })
        );
    }
}
