use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pumpkin_plugin_api::uuid::Uuid;

use crate::claiming::{PendingCorners, ShovelMode};
use crate::config::Config;
use crate::economy::PlayerStore;
use crate::model::{Claim, ClaimError, ClaimId, ClaimStore, Rect};
use crate::pvault::Currency;

const STALE_AFTER_S: u64 = 60;

pub struct VizSession {
    pub claim_id: ClaimId,
    pub expires_at: u64,
    pub origin: (i32, i32),
    pub blocks: Vec<(i32, i32, i32, u16)>,
}

pub struct Shot {
    pub shooter: Uuid,
    pub at_epoch_s: u64,
}

#[derive(Default)]
pub struct PluginState {
    pub store: ClaimStore,
    pub players: PlayerStore,
    pub cfg: Config,
    pub dirty: bool,
    pub players_dirty: bool,
    pub last_expiry_sweep: u64,
    pub pending: PendingCorners,
    pub shovel_mode: HashMap<String, ShovelMode>,
    pub admin_ignore: HashSet<String>,
    pub last_msg: HashMap<String, u64>,
    pub last_trapped: HashMap<String, u64>,
    pub last_tool_click_ms: HashMap<String, u64>,
    pub active_viz: HashMap<String, VizSession>,
    pub shots: HashMap<i32, Shot>,
    pub currency: Option<Currency>,
}

impl PluginState {
    pub fn is_admin(&self, uuid: &str) -> bool {
        self.admin_ignore.contains(uuid)
    }

    pub fn budget_for(&self, uuid: &str) -> Option<i64> {
        (!self.is_admin(uuid)).then(|| self.players.remaining_blocks(uuid, &self.store))
    }

    pub fn create_claim(
        &mut self,
        world: &str,
        uuid: &str,
        name: &str,
        rect: Rect,
    ) -> Result<Claim, ClaimError> {
        let budget = self.budget_for(uuid);
        let id = self.store.try_create(
            world.to_string(),
            uuid.to_string(),
            name.to_string(),
            rect,
            now_epoch_s(),
            budget,
        )?;
        self.dirty = true;
        Ok(self.store.claims[&id].clone())
    }

    pub fn remove_claims(&mut self, ids: &[ClaimId]) {
        for id in ids {
            self.store.remove(*id);
            self.dirty = true;
        }
    }

    pub fn adjust_blocks(&mut self, uuid: &str, amount: i64) -> Option<i64> {
        let accrued = self.players.adjust_blocks(uuid, amount)?;
        self.players_dirty = true;
        Some(accrued)
    }

    pub fn trapped_wait(&self, uuid: &str, now: u64) -> u64 {
        self.last_trapped
            .get(uuid)
            .map_or(0, |last| self.cfg.trapped_wait(*last, now))
    }

    pub fn prune_stale(&mut self) {
        let now = now_epoch_s();
        let now_ms = now_epoch_ms();
        self.pending.prune_expired(now);
        self.last_msg
            .retain(|_, at| now.saturating_sub(*at) < STALE_AFTER_S);
        self.last_tool_click_ms
            .retain(|_, at| now_ms.saturating_sub(*at) < STALE_AFTER_S * 1000);
        self.shots
            .retain(|_, shot| now.saturating_sub(shot.at_epoch_s) < STALE_AFTER_S);
        self.last_trapped
            .retain(|_, at| self.cfg.trapped_wait(*at, now) > 0);
    }
}

static STATE: LazyLock<RwLock<PluginState>> = LazyLock::new(RwLock::default);

pub fn state() -> RwLockWriteGuard<'static, PluginState> {
    STATE.write().unwrap_or_else(|e| e.into_inner())
}

pub fn state_read() -> RwLockReadGuard<'static, PluginState> {
    STATE.read().unwrap_or_else(|e| e.into_inner())
}

fn since_epoch() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

pub fn now_epoch_s() -> u64 {
    since_epoch().as_secs()
}

pub fn now_epoch_ms() -> u64 {
    since_epoch().as_millis() as u64
}
