//! Plugin configuration, persisted as `data/config.json`.
//!
//! Pure serde types — host-testable. Unknown fields are ignored and missing
//! fields take defaults, so old config files keep working as options are added.

use serde::{Deserialize, Serialize};

/// Runtime-tunable settings. A file with the defaults is written on first run
/// so operators can discover and edit the options.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Config {
    /// Claim blocks earned per hour of play time.
    pub claim_blocks_per_hour: u32,
    /// Claim blocks a player starts with on first join.
    pub initial_claim_blocks: u32,
    /// Cap on accrued claim blocks. `0` = uncapped.
    pub max_accrued_claim_blocks: u32,
    /// Claims of players offline for more than this many days are deleted.
    /// `0` = expiry disabled (the default).
    pub claim_expiry_days: u32,
    /// When `true`, explosions outside every claim (in the wilderness) are also
    /// cancelled. Inside claims, explosions are governed per-claim by the
    /// `explosions_allowed` flag (`/claimexplosions`). Defaults to `false`, so
    /// wilderness explosions behave vanilla.
    pub block_explosions_in_wilderness: bool,
    /// Explosions detonated outside a claim but within this many blocks of one
    /// are also cancelled, unless every claim in range allows explosions.
    ///
    /// Blocks in a protected claim survive any blast; the buffer also keeps
    /// entities near the border from being hurt. Sized for vanilla reach: TNT ~8
    /// blocks, charged creepers and end crystals ~12. `0` disables the buffer.
    pub explosion_buffer_blocks: u32,
    /// Seconds a player must wait between uses of `/trapped`. `0` = no cooldown.
    pub trapped_cooldown_seconds: u32,
    /// Master switch for the optional PVault currency integration
    /// (`/buyclaimblocks`, `/sellclaimblocks`). When `false`, or when PVault is
    /// absent, the commands report that buying is unavailable and the
    /// time-accrual economy keeps working unchanged.
    pub pvault_enabled: bool,
    /// Minor currency units charged per claim block bought via `/buyclaimblocks`.
    pub claim_block_buy_price: i64,
    /// Minor currency units refunded per claim block sold via `/sellclaimblocks`.
    /// `0` disables selling. Clamped to `claim_block_buy_price` on load (see
    /// [`Config::clamp_sell_price`]) so buy-then-sell can never mint money.
    pub claim_block_sell_price: i64,
    /// Upper bound on the amount a single buy/sell command may specify, to bound
    /// the damage of a typo.
    pub max_purchase_blocks: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            claim_blocks_per_hour: 10,
            initial_claim_blocks: 200,
            max_accrued_claim_blocks: 0,
            claim_expiry_days: 0,
            block_explosions_in_wilderness: false,
            explosion_buffer_blocks: 8,
            trapped_cooldown_seconds: 300,
            pvault_enabled: true,
            claim_block_buy_price: 100,
            claim_block_sell_price: 0,
            max_purchase_blocks: 10_000,
        }
    }
}

impl Config {
    /// Clamps `claim_block_sell_price` down to `claim_block_buy_price` when an
    /// operator has configured it higher, and reports whether it changed.
    ///
    /// A sell price above the buy price would let a player buy blocks and sell
    /// them back for a profit — an infinite money loop — so we refuse it. The
    /// caller logs a warning when this returns `true`.
    pub fn clamp_sell_price(&mut self) -> bool {
        if self.claim_block_sell_price > self.claim_block_buy_price {
            self.claim_block_sell_price = self.claim_block_buy_price;
            true
        } else {
            false
        }
    }

    /// Seconds left at `now` before a player who last used `/trapped` at `last`
    /// may use it again (`0` = now).
    pub fn trapped_wait(&self, last: u64, now: u64) -> u64 {
        u64::from(self.trapped_cooldown_seconds).saturating_sub(now.saturating_sub(last))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = Config::default();
        assert_eq!(c.claim_blocks_per_hour, 10);
        assert_eq!(c.initial_claim_blocks, 200);
        assert_eq!(c.max_accrued_claim_blocks, 0);
        assert_eq!(c.claim_expiry_days, 0); // expiry off by default
        assert!(!c.block_explosions_in_wilderness); // wilderness explosions allowed
        assert_eq!(c.trapped_cooldown_seconds, 300);
        assert!(c.pvault_enabled); // integration on by default (no-op without PVault)
        assert_eq!(c.claim_block_buy_price, 100);
        assert_eq!(c.claim_block_sell_price, 0); // selling disabled by default
        assert_eq!(c.max_purchase_blocks, 10_000);
    }

    #[test]
    fn partial_file_takes_defaults_for_missing_fields() {
        let c: Config = serde_json::from_str(r#"{ "claim_blocks_per_hour": 25 }"#).unwrap();
        assert_eq!(c.claim_blocks_per_hour, 25);
        assert_eq!(c.initial_claim_blocks, 200);
        assert_eq!(c.claim_expiry_days, 0);
        assert!(!c.block_explosions_in_wilderness);
        assert_eq!(c.trapped_cooldown_seconds, 300);
        // New PVault fields fall back to their defaults on an old config file.
        assert!(c.pvault_enabled);
        assert_eq!(c.claim_block_buy_price, 100);
        assert_eq!(c.max_purchase_blocks, 10_000);
    }

    #[test]
    fn round_trips() {
        let c = Config {
            claim_blocks_per_hour: 42,
            initial_claim_blocks: 5,
            max_accrued_claim_blocks: 1000,
            claim_expiry_days: 90,
            block_explosions_in_wilderness: true,
            explosion_buffer_blocks: 12,
            trapped_cooldown_seconds: 60,
            pvault_enabled: false,
            claim_block_buy_price: 250,
            claim_block_sell_price: 200,
            max_purchase_blocks: 500,
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<Config>(&json).unwrap(), c);
    }

    #[test]
    fn trapped_wait_counts_down() {
        let mut c = Config::default();
        assert_eq!(c.trapped_wait(1000, 1000), 300);
        assert_eq!(c.trapped_wait(1000, 1299), 1);
        assert_eq!(c.trapped_wait(1000, 1300), 0);
        c.trapped_cooldown_seconds = 0;
        assert_eq!(c.trapped_wait(1000, 1000), 0);
    }

    #[test]
    fn clamp_sell_price_prevents_money_loop() {
        // Sell above buy: clamped down to the buy price, reports the change.
        let mut c = Config {
            claim_block_buy_price: 100,
            claim_block_sell_price: 150,
            ..Config::default()
        };
        assert!(c.clamp_sell_price());
        assert_eq!(c.claim_block_sell_price, 100);
        // Already at or below buy: untouched, reports no change.
        assert!(!c.clamp_sell_price());
        assert_eq!(c.claim_block_sell_price, 100);

        let mut low = Config {
            claim_block_buy_price: 100,
            claim_block_sell_price: 40,
            ..Config::default()
        };
        assert!(!low.clamp_sell_price());
        assert_eq!(low.claim_block_sell_price, 40);
    }
}
