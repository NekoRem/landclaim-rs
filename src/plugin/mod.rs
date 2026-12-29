mod commands;
mod events;
mod hud;
mod messages;
mod persistence;
mod protect;
mod pvault_ipc;
mod state;
mod tools;
mod viz;

use std::future::ready;
use std::path::{Path, PathBuf};

use pumpkin_plugin_api::ipc::{IpcMessage, PluginId};
use pumpkin_plugin_api::scheduler::schedule_repeating_task;
use pumpkin_plugin_api::{Context, Plugin, PluginMetadata, Server, permissions, register_plugin};

use crate::{api, economy, perms, storage};
use state::{PluginState, now_epoch_s, state, state_read};

const TICKS_PER_SECOND: u64 = 20;
const AUTOSAVE_PERIOD_TICKS: u64 = 5 * TICKS_PER_SECOND;
const VIZ_SWEEP_PERIOD_TICKS: u64 = 2 * TICKS_PER_SECOND;
const ADMIN_CHECK_PERIOD_TICKS: u64 = TICKS_PER_SECOND;
const ACCRUAL_PERIOD_S: u64 = 60;
const EXPIRY_SWEEP_INTERVAL_S: u64 = 3600;

struct LandClaim;

impl Plugin for LandClaim {
    fn new() -> Self {
        LandClaim
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "landclaim".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            authors: vec!["reasanka".to_string()],
            description: "GriefPrevention-style land claims with tiered trust and \
                          event-based grief protection."
                .to_string(),
            dependencies: vec![],
            permissions: vec![
                permissions::FS_READ_DATA.into(),
                permissions::FS_WRITE_DATA.into(),
            ],
        }
    }

    async fn on_load(&self, context: Context) -> Result<(), String> {
        let dir = PathBuf::from(context.get_data_folder());
        load_state(&dir);

        protect::register_all(&context);
        commands::register_all(&context).await?;
        hud::register_all(&context);
        tools::register_all(&context);
        schedule_tasks(dir);

        tracing::info!("LandClaim ready");
        Ok(())
    }

    async fn on_unload(&self, context: Context) -> Result<(), String> {
        persistence::save_all(Path::new(&context.get_data_folder()));
        Ok(())
    }

    async fn handle_ipc_message(
        &self,
        sender: PluginId,
        message: IpcMessage,
    ) -> Result<IpcMessage, String> {
        let (reply, audit) = run_api_request(&sender, &message);
        if let Some(audit) = audit {
            tracing::info!("{audit}");
        }
        Ok(reply)
    }
}

fn load_state(dir: &Path) {
    let store = storage::load_claims(dir);
    let players = storage::load_players(dir);
    let mut cfg = storage::load_config(dir);
    if cfg.clamp_sell_price() {
        tracing::warn!(
            "claim_block_sell_price exceeds claim_block_buy_price; clamped to the buy price \
             to prevent a buy/sell money loop"
        );
    }
    tracing::info!(
        "LandClaim loaded {} claim(s) from {}",
        store.claims.len(),
        dir.display()
    );

    let mut st = state();
    st.store = store;
    st.players = players;
    st.cfg = cfg;
    remove_expired_claims(&mut st, now_epoch_s());
}

fn schedule_tasks(dir: PathBuf) {
    schedule_repeating_task(
        AUTOSAVE_PERIOD_TICKS,
        AUTOSAVE_PERIOD_TICKS,
        move |_server| {
            state().prune_stale();
            persistence::save_changed(&dir);
            ready(())
        },
    );

    let accrual_ticks = ACCRUAL_PERIOD_S * TICKS_PER_SECOND;
    schedule_repeating_task(accrual_ticks, accrual_ticks, |server| {
        credit_play_time(&server);
        ready(())
    });

    schedule_repeating_task(VIZ_SWEEP_PERIOD_TICKS, VIZ_SWEEP_PERIOD_TICKS, |server| {
        viz::revert_due(&server);
        ready(())
    });

    schedule_repeating_task(
        ADMIN_CHECK_PERIOD_TICKS,
        ADMIN_CHECK_PERIOD_TICKS,
        end_unauthorized_bypasses,
    );
}

async fn end_unauthorized_bypasses(server: Server) {
    let bypassing: Vec<String> = state_read().admin_ignore.iter().cloned().collect();
    for uuid in bypassing {
        let player =
            pumpkin_plugin_api::uuid::parse(&uuid).and_then(|id| server.get_player_by_uuid(id));
        if let Some(player) = &player
            && player.has_permission(perms::ADMIN.to_string()).await
        {
            continue;
        }
        state().admin_ignore.remove(&uuid);
        if let Some(player) = player {
            messages::info(
                &player,
                "Admin ignore OFF: you no longer have permission for it.",
            );
        }
    }
}

fn credit_play_time(server: &Server) {
    let online: Vec<(String, String)> = server
        .get_all_players()
        .into_iter()
        .map(|p| (p.get_id().to_string(), p.get_name()))
        .collect();
    let now = now_epoch_s();

    let mut guard = state();
    let st: &mut PluginState = &mut guard;
    for (uuid, name) in &online {
        st.players.touch(uuid, name, now, &st.cfg);
        st.players
            .add_play_time(uuid, ACCRUAL_PERIOD_S, now, &st.cfg);
        st.players_dirty = true;
    }
    if now.saturating_sub(st.last_expiry_sweep) >= EXPIRY_SWEEP_INTERVAL_S {
        remove_expired_claims(st, now);
    }
}

fn remove_expired_claims(st: &mut PluginState, now: u64) {
    st.last_expiry_sweep = now;
    let expired = economy::expired_claims(&st.store, &st.players, now, &st.cfg);
    if !expired.is_empty() {
        st.remove_claims(&expired);
        tracing::info!("LandClaim expired {} inactive claim(s)", expired.len());
    }
}

fn run_api_request(sender: &str, message: &[u8]) -> (Vec<u8>, Option<String>) {
    let now = now_epoch_s();
    let mut guard = state();
    let st: &mut PluginState = &mut guard;
    let mut stores = api::Stores {
        claims: &mut st.store,
        players: &mut st.players,
        cfg: &st.cfg,
        admin_ignore: &st.admin_ignore,
    };
    let (reply, effects) = api::handle(&mut stores, sender, message, now);
    st.dirty |= effects.claims_changed;
    st.players_dirty |= effects.players_changed;
    (reply, effects.audit)
}

register_plugin!(LandClaim);
