use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::model::{Claim, ClaimId, ClaimStore};

const SECONDS_PER_HOUR: u64 = 3600;
const SECONDS_PER_DAY: u64 = 86_400;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerData {
    pub name: String,
    pub accrued_blocks: i64,
    pub partial_hour_s: u64,
    pub last_seen_epoch_s: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PlayerStore {
    pub players: HashMap<String, PlayerData>,
}

impl PlayerStore {
    pub fn touch(&mut self, uuid: &str, name: &str, now: u64, cfg: &Config) -> bool {
        let is_new = self.ensure(uuid, cfg);
        let player = self.players.get_mut(uuid).expect("ensured above");
        player.name = name.to_string();
        player.last_seen_epoch_s = now;
        is_new
    }

    pub fn ensure(&mut self, uuid: &str, cfg: &Config) -> bool {
        if self.players.contains_key(uuid) {
            return false;
        }
        self.players.insert(
            uuid.to_string(),
            PlayerData {
                accrued_blocks: i64::from(cfg.initial_claim_blocks),
                ..PlayerData::default()
            },
        );
        true
    }

    pub fn add_play_time(&mut self, uuid: &str, seconds: u64, now: u64, cfg: &Config) -> i64 {
        let Some(player) = self.players.get_mut(uuid) else {
            return 0;
        };
        player.last_seen_epoch_s = now;
        player.partial_hour_s += seconds;
        let hours = player.partial_hour_s / SECONDS_PER_HOUR;
        player.partial_hour_s %= SECONDS_PER_HOUR;

        let mut granted = hours as i64 * i64::from(cfg.claim_blocks_per_hour);
        if cfg.max_accrued_claim_blocks > 0 {
            let cap = i64::from(cfg.max_accrued_claim_blocks);
            granted = granted.min((cap - player.accrued_blocks).max(0));
        }
        player.accrued_blocks += granted;
        granted
    }

    pub fn accrued_blocks(&self, uuid: &str) -> i64 {
        self.players.get(uuid).map_or(0, |p| p.accrued_blocks)
    }

    pub fn adjust_blocks(&mut self, uuid: &str, amount: i64) -> Option<i64> {
        let player = self.players.get_mut(uuid)?;
        player.accrued_blocks += amount;
        Some(player.accrued_blocks)
    }

    pub fn remaining_blocks(&self, uuid: &str, store: &ClaimStore) -> i64 {
        self.accrued_blocks(uuid) - store.used_blocks(uuid)
    }

    pub fn find_trusted(&self, claim: &Claim, target: &str) -> Vec<String> {
        let key = target.to_ascii_lowercase();
        if claim.trusts.contains_key(&key) {
            return vec![key];
        }
        claim
            .trusts
            .keys()
            .filter(|uuid| {
                self.players
                    .get(*uuid)
                    .is_some_and(|p| p.name.eq_ignore_ascii_case(target))
            })
            .cloned()
            .collect()
    }

    fn last_active(&self, claim: &Claim) -> u64 {
        self.players
            .get(&claim.owner)
            .map_or(0, |p| p.last_seen_epoch_s)
            .max(claim.created_at_epoch_s)
    }
}

pub fn expired_claims(
    store: &ClaimStore,
    players: &PlayerStore,
    now: u64,
    cfg: &Config,
) -> Vec<ClaimId> {
    if cfg.claim_expiry_days == 0 {
        return Vec::new();
    }
    let max_inactive_s = u64::from(cfg.claim_expiry_days) * SECONDS_PER_DAY;
    store
        .claims
        .values()
        .filter(|c| !c.is_subdivision())
        .filter(|c| now.saturating_sub(players.last_active(c)) > max_inactive_s)
        .map(|c| c.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Rect, TrustLevel};

    fn cfg() -> Config {
        Config::default()
    }

    #[test]
    fn trusted_players_are_found_by_last_known_name_or_key() {
        let mut claims = ClaimStore::default();
        let rect = Rect::from_corners(0, 0, 20, 20);
        let id = claims
            .try_create("w".into(), "alice".into(), "Alice".into(), rect, 0, None)
            .unwrap();
        let claim = claims.claims.get_mut(&id).unwrap();
        for key in ["uuid-1", "uuid-2", "uuid-3", "public"] {
            claim.trusts.insert(key.into(), TrustLevel::Build);
        }
        let mut players = PlayerStore::default();
        for (uuid, name) in [
            ("uuid-1", "Bob"),
            ("uuid-2", "Sam"),
            ("uuid-3", "Sam"),
            ("uuid-4", "Eve"),
        ] {
            players.touch(uuid, name, 0, &cfg());
        }

        let claim = &claims.claims[&id];
        assert_eq!(players.find_trusted(claim, "bob"), ["uuid-1"]);
        assert_eq!(players.find_trusted(claim, "UUID-1"), ["uuid-1"]);
        assert_eq!(players.find_trusted(claim, "Public"), ["public"]);
        assert_eq!(players.find_trusted(claim, "Sam").len(), 2);
        assert!(players.find_trusted(claim, "Eve").is_empty());
    }

    #[test]
    fn touch_grants_initial_once() {
        let mut ps = PlayerStore::default();
        assert!(ps.touch("u1", "Alice", 100, &cfg()));
        assert_eq!(ps.players["u1"].accrued_blocks, 200);
        assert!(!ps.touch("u1", "Alicia", 200, &cfg()));
        assert_eq!(ps.players["u1"].accrued_blocks, 200);
        assert_eq!(ps.players["u1"].name, "Alicia");
        assert_eq!(ps.players["u1"].last_seen_epoch_s, 200);
    }

    #[test]
    fn ensure_creates_with_initial_grant_and_no_last_seen() {
        let mut ps = PlayerStore::default();
        assert!(ps.ensure("u1", &cfg()));
        let p = &ps.players["u1"];
        assert_eq!(p.accrued_blocks, 200);
        assert_eq!(p.name, "");
        assert_eq!(p.last_seen_epoch_s, 0);
    }

    #[test]
    fn ensure_is_a_no_op_for_an_existing_record() {
        let mut ps = PlayerStore::default();
        ps.touch("u1", "Alice", 500, &cfg());
        ps.add_play_time("u1", 3600, 500, &cfg());
        assert!(!ps.ensure("u1", &cfg()));
        let p = &ps.players["u1"];
        assert_eq!(p.accrued_blocks, 210);
        assert_eq!(p.name, "Alice");
        assert_eq!(p.last_seen_epoch_s, 500);
    }

    #[test]
    fn accrual_converts_whole_hours_at_rate() {
        let mut ps = PlayerStore::default();
        ps.touch("u1", "A", 0, &cfg());
        assert_eq!(ps.add_play_time("u1", 3540, 1, &cfg()), 0);
        assert_eq!(ps.add_play_time("u1", 60, 2, &cfg()), 10);
        assert_eq!(ps.players["u1"].accrued_blocks, 210);
        assert_eq!(ps.add_play_time("u1", 7200, 3, &cfg()), 20);
    }

    #[test]
    fn accrual_respects_cap() {
        let mut c = cfg();
        c.max_accrued_claim_blocks = 205;
        let mut ps = PlayerStore::default();
        ps.touch("u1", "A", 0, &c);
        assert_eq!(ps.add_play_time("u1", 3600, 1, &c), 5);
        assert_eq!(ps.add_play_time("u1", 3600, 2, &c), 0);
        assert_eq!(ps.players["u1"].accrued_blocks, 205);
    }

    #[test]
    fn remaining_subtracts_claimed_area() {
        let mut ps = PlayerStore::default();
        ps.touch("u1", "A", 0, &cfg());
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        assert_eq!(ps.remaining_blocks("u1", &store), 100);
        assert_eq!(ps.remaining_blocks("unknown", &store), 0);
    }

    #[test]
    fn remaining_blocks_ignores_subdivisions() {
        let mut ps = PlayerStore::default();
        ps.touch("u1", "A", 0, &cfg());
        let mut store = ClaimStore::default();
        let p = store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        store
            .try_create_child(p, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        assert_eq!(ps.remaining_blocks("u1", &store), 100);
    }

    #[test]
    fn expiry_lists_only_top_level_children_cascade() {
        let mut c = cfg();
        c.claim_expiry_days = 10;
        let day = 86_400;
        let mut store = ClaimStore::default();
        let p = store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let child = store
            .try_create_child(p, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        let expired = expired_claims(&store, &PlayerStore::default(), 11 * day, &c);
        assert_eq!(expired, vec![p]);
        assert!(!expired.contains(&child));
    }

    #[test]
    fn expiry_disabled_by_default() {
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let ps = PlayerStore::default();
        assert!(expired_claims(&store, &ps, 10_000_000_000, &cfg()).is_empty());
    }

    #[test]
    fn expiry_uses_last_seen_and_falls_back_to_creation() {
        let mut c = cfg();
        c.claim_expiry_days = 10;
        let day = 86_400;
        let mut store = ClaimStore::default();
        let old = store
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        store
            .try_create(
                "w".into(),
                "u2".into(),
                "B".into(),
                Rect::from_corners(50, 50, 59, 59),
                0,
                None,
            )
            .unwrap();
        let mut ps = PlayerStore::default();
        ps.touch("u2", "B", 11 * day, &c);
        let expired = expired_claims(&store, &ps, 11 * day, &c);
        assert_eq!(expired, vec![old]);
        let mut store2 = ClaimStore::default();
        store2
            .try_create(
                "w".into(),
                "u3".into(),
                "C".into(),
                Rect::from_corners(0, 0, 9, 9),
                10 * day,
                None,
            )
            .unwrap();
        assert!(expired_claims(&store2, &PlayerStore::default(), 11 * day, &c).is_empty());
    }
}
