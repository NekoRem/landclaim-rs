use pumpkin_plugin_api::common::{BlockPos, GameMode, Hand};
use pumpkin_plugin_api::events::{
    BlockPlaceEvent, EventHandler, PlayerDropItemEvent, PlayerItemHeldEvent, PlayerJoinEvent,
    PlayerRespawnEvent,
};
use pumpkin_plugin_api::player::Player;
use pumpkin_plugin_api::{Context, EventRef, ItemStack, Server};

use crate::blocks;
use crate::claiming::{Click, ShovelMode, ShovelOutcome};
use crate::model::{Claim, ClaimError, Rect};
use crate::perms;

use super::events::{read_event, register_observer};
use super::messages::{dimensions, plot_suffix};
use super::state::{PluginState, now_epoch_ms, now_epoch_s, state, state_read};
use super::{messages, viz};

const CLICK_DEBOUNCE_MS: u64 = 300;
const STARTER_CLAIM_RADIUS: i32 = 5;
const INVENTORY_SLOTS: u8 = 36;

struct Tools;

pub fn register_all(ctx: &Context) {
    register_observer::<PlayerJoinEvent>(ctx, Tools);
    register_observer::<PlayerRespawnEvent>(ctx, Tools);
    register_observer::<PlayerItemHeldEvent>(ctx, Tools);
    register_observer::<PlayerDropItemEvent>(ctx, Tools);
    register_observer::<BlockPlaceEvent>(ctx, Tools);
}

impl EventHandler<PlayerJoinEvent> for Tools {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        let uuid = data.player.get_id().to_string();
        let name = data.player.get_name();
        let (is_new, initial_blocks) = {
            let mut guard = state();
            let st: &mut PluginState = &mut guard;
            st.players_dirty = true;
            let is_new = st.players.touch(&uuid, &name, now_epoch_s(), &st.cfg);
            (is_new, st.cfg.initial_claim_blocks)
        };
        give_shovel_if_missing(&data.player).await;
        if is_new {
            messages::info(
                &data.player,
                &format!(
                    "You start with {initial_blocks} claim blocks and earn more by playing. See /claimblocks."
                ),
            );
        }
    }
}

impl EventHandler<PlayerRespawnEvent> for Tools {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerRespawnEvent>) {
        if let Some(data) = read_event(&event) {
            give_shovel_if_missing(&data.player).await;
        }
    }
}

impl EventHandler<PlayerItemHeldEvent> for Tools {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerItemHeldEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        if !holds_shovel(&data.player, data.new_slot).await {
            cancel_selection(&data.player);
        }
    }
}

impl EventHandler<PlayerDropItemEvent> for Tools {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerDropItemEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        if blocks::is_claim_tool(&data.item_name) {
            cancel_selection(&data.player);
        }
    }
}

impl EventHandler<BlockPlaceEvent> for Tools {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockPlaceEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        if data.cancelled
            || data.block_placed != "minecraft:chest"
            || !can_claim_by_hand(&data.player)
            || !has_permission(&data.player, perms::CLAIM).await
        {
            return;
        }
        if let Some(claim) = create_starter_claim(&data.player, data.block_pos) {
            messages::ok(
                &data.player,
                &format!(
                    "A {}x{} claim was created around your first chest. Use the golden shovel to expand it, or /abandonclaim to remove it.",
                    claim.width(),
                    claim.length()
                ),
            );
            viz::show_border(&data.player, &claim);
        }
    }
}

fn can_claim_by_hand(player: &Player) -> bool {
    matches!(
        player.get_gamemode(),
        GameMode::Survival | GameMode::Creative
    )
}

async fn has_permission(player: &Player, node: &str) -> bool {
    player.has_permission(node.to_string()).await
}

fn create_starter_claim(player: &Player, chest: BlockPos) -> Option<Claim> {
    let uuid = player.get_id().to_string();
    let name = player.get_name();
    let world = player.get_world().get_dimension();

    let mut st = state();
    let has_claims = !st.store.claims_of(&uuid).is_empty();
    if has_claims || st.store.claim_at(&world, chest.x, chest.z).is_some() {
        return None;
    }
    let rect = Rect::around(chest.x, chest.z, STARTER_CLAIM_RADIUS);
    st.create_claim(&world, &uuid, &name, rect).ok()
}

async fn holds_shovel(player: &Player, slot: u8) -> bool {
    match player.get_inventory_item(slot) {
        Some(item) => blocks::is_claim_tool(&item.get_registry_key().await),
        None => false,
    }
}

async fn give_shovel_if_missing(player: &Player) {
    if matches!(player.get_gamemode(), GameMode::Spectator) {
        return;
    }
    for slot in 0..INVENTORY_SLOTS {
        if holds_shovel(player, slot).await {
            return;
        }
    }
    let shovel = ItemStack::new("minecraft:golden_shovel", 1);
    let did_not_fit = player.get_inventory().give_item(shovel, false).await;
    if did_not_fit.is_none() {
        messages::info(
            player,
            "You received a golden shovel — right-click two corners of unclaimed land to claim it.",
        );
    }
}

fn cancel_selection(player: &Player) {
    let uuid = player.get_id().to_string();
    let has_selection = state_read().pending.get(&uuid, now_epoch_s()).is_some();
    if has_selection {
        state().pending.clear(&uuid);
        messages::info(
            player,
            "Claim selection cancelled (golden shovel put away).",
        );
    }
}

pub async fn handle_click(player: &Player, pos: BlockPos) -> bool {
    let Some(item) = player.get_item_in_hand(Hand::Right) else {
        return false;
    };
    let item = item.get_registry_key().await;
    if blocks::is_claim_tool(&item) && can_claim_by_hand(player) {
        if !is_duplicate_click(player) {
            use_shovel(player, pos).await;
        }
        true
    } else if blocks::is_inspect_tool(&item) {
        if !is_duplicate_click(player) {
            inspect(player, pos);
        }
        true
    } else {
        false
    }
}

fn is_duplicate_click(player: &Player) -> bool {
    let uuid = player.get_id().to_string();
    let now = now_epoch_ms();
    let mut st = state();
    let last = st.last_tool_click_ms.get(&uuid).copied().unwrap_or(0);
    let is_duplicate = now.saturating_sub(last) < CLICK_DEBOUNCE_MS;
    if !is_duplicate {
        st.last_tool_click_ms.insert(uuid, now);
    }
    is_duplicate
}

enum Feedback {
    Info(String),
    Success(String, Claim),
    Conflict(String, Option<Claim>),
}

async fn use_shovel(player: &Player, pos: BlockPos) {
    let can_claim = has_permission(player, perms::CLAIM).await;
    let can_subdivide = has_permission(player, perms::SUBDIVIDE).await;
    let uuid = player.get_id().to_string();
    let name = player.get_name();
    let world = player.get_world().get_dimension();

    let feedback = {
        let mut guard = state();
        let st: &mut PluginState = &mut guard;
        let click = Click {
            uuid: &uuid,
            name: &name,
            world: &world,
            x: pos.x,
            z: pos.z,
            now: now_epoch_s(),
            admin: st.is_admin(&uuid),
            can_claim,
            can_subdivide,
            budget: st.budget_for(&uuid),
            mode: st.shovel_mode.get(&uuid).copied().unwrap_or_default(),
        };
        let outcome = st.pending.click(&mut st.store, click);
        st.dirty |= matches!(
            outcome,
            ShovelOutcome::Created(_) | ShovelOutcome::CreatedChild(_) | ShovelOutcome::Resized(_)
        );
        describe_outcome(st, outcome, click)
    };

    match feedback {
        Feedback::Info(text) => messages::info(player, &text),
        Feedback::Success(text, claim) => {
            messages::ok(player, &text);
            viz::show_border(player, &claim);
        }
        Feedback::Conflict(text, claim) => {
            messages::info(player, &text);
            if let Some(claim) = claim {
                viz::show_border(player, &claim);
            }
        }
    }
}

fn describe_outcome(st: &PluginState, outcome: ShovelOutcome, click: Click<'_>) -> Feedback {
    let claim = |id| st.store.claims[&id].clone();
    let clicked_claim = || st.store.claim_at(click.world, click.x, click.z).cloned();
    match outcome {
        ShovelOutcome::FirstCorner => Feedback::Info(
            match click.mode {
                ShovelMode::Basic => {
                    "Claim corner set. Right-click the opposite corner with the golden shovel."
                }
                ShovelMode::Subdivide => {
                    "Subdivision corner set. Right-click the opposite corner inside your claim."
                }
            }
            .into(),
        ),
        ShovelOutcome::CrossWorld => Feedback::Info(
            "Selection restarted in this world. Right-click the opposite corner.".into(),
        ),
        ShovelOutcome::ResizeStarted(id) => Feedback::Info(format!(
            "Resizing claim #{id}: corner picked up. Right-click where you want this corner."
        )),
        ShovelOutcome::Created(id) => {
            let claim = claim(id);
            let text = format!(
                "Claim created: {}. Use /trust <player> to share it.",
                dimensions(&claim)
            );
            Feedback::Success(text, claim)
        }
        ShovelOutcome::CreatedChild(id) => {
            let claim = claim(id);
            let text = format!(
                "Subdivision created: {}. Use /trust here to share just this plot, or /restrictsubclaim so it stops inheriting the parent's trust.",
                dimensions(&claim)
            );
            Feedback::Success(text, claim)
        }
        ShovelOutcome::Resized(id) => {
            let claim = claim(id);
            let text = format!("Claim #{id} resized to {}.", dimensions(&claim));
            Feedback::Success(text, claim)
        }
        ShovelOutcome::NotYourClaim => Feedback::Info(
            "You can only subdivide claims you own. Stand inside your own claim and right-click."
                .into(),
        ),
        ShovelOutcome::NoPermission => {
            Feedback::Info("You don't have permission to do that with the golden shovel.".into())
        }
        ShovelOutcome::InsideClaim { owner_name } => {
            let text = format!(
                "This land is already claimed by {owner_name}. To resize your own claim, right-click one of its corners."
            );
            Feedback::Conflict(text, clicked_claim())
        }
        ShovelOutcome::Failed(error @ ClaimError::Overlaps { .. }) => {
            Feedback::Conflict(messages::claim_error(&error), clicked_claim())
        }
        ShovelOutcome::Failed(error) => Feedback::Info(messages::claim_error(&error)),
    }
}

fn inspect(player: &Player, pos: BlockPos) {
    let uuid = player.get_id().to_string();
    let world = player.get_world().get_dimension();
    let found = {
        let st = state_read();
        st.store.claim_at(&world, pos.x, pos.z).map(|claim| {
            let trust = st
                .store
                .effective_trust(claim, &uuid)
                .map_or("none", |level| level.name());
            let text = format!(
                "Claim #{}{} owned by {} — ({}, {}) to ({}, {}). Your trust: {trust}.",
                claim.id,
                plot_suffix(claim),
                claim.owner_name,
                claim.min_x,
                claim.min_z,
                claim.max_x,
                claim.max_z,
            );
            (text, claim.clone())
        })
    };
    match found {
        Some((text, claim)) => {
            messages::info(player, &text);
            viz::show_border(player, &claim);
        }
        None => messages::info(player, "This area is unclaimed."),
    }
}
