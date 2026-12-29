use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::events::{
    BlockBreakEvent, BlockBurnEvent, BlockDispenseEvent, BlockExplodeEvent, BlockFromToEvent,
    BlockIgniteEvent, BlockPistonExtendEvent, BlockPistonRetractEvent, BlockPlaceEvent,
    EntityDamageByEntityEvent, EntityExplodeEvent, EventHandler, PlayerBedEnterEvent,
    PlayerBucketEmptyEvent, PlayerBucketFillEvent, PlayerInteractEntityEvent, PlayerInteractEvent,
    ProjectileLaunchEvent, SignChangeEvent, TntPrimeEvent, VehicleDamageEvent,
};
use pumpkin_plugin_api::events_wit::{
    EntityInteractionAction, InteractAction, PlayerInteractEvent as Interaction,
};
use pumpkin_plugin_api::player::Player;
use pumpkin_plugin_api::world::{BlockDirection, BlockState, Entity, World};
use pumpkin_plugin_api::{Context, EventRef, Server};

use crate::blocks::{self, BlockClass, ItemUse};
use crate::model::{ClaimId, TrustLevel};
use crate::piston;

use super::events::{read_event, register_blocking, write_event};
use super::state::{PluginState, Shot, now_epoch_s, state, state_read};
use super::{messages, tools};

const ITEM_REACH: f64 = 5.0;

struct Protection;

pub fn register_all(ctx: &Context) {
    register_blocking::<BlockBreakEvent>(ctx, Protection);
    register_blocking::<BlockPlaceEvent>(ctx, Protection);
    register_blocking::<PlayerInteractEvent>(ctx, Protection);
    register_blocking::<PlayerInteractEntityEvent>(ctx, Protection);
    register_blocking::<EntityDamageByEntityEvent>(ctx, Protection);
    register_blocking::<VehicleDamageEvent>(ctx, Protection);
    register_blocking::<ProjectileLaunchEvent>(ctx, Protection);
    register_blocking::<PlayerBucketEmptyEvent>(ctx, Protection);
    register_blocking::<PlayerBucketFillEvent>(ctx, Protection);
    register_blocking::<PlayerBedEnterEvent>(ctx, Protection);
    register_blocking::<SignChangeEvent>(ctx, Protection);
    register_blocking::<BlockIgniteEvent>(ctx, Protection);
    register_blocking::<BlockBurnEvent>(ctx, Protection);
    register_blocking::<BlockFromToEvent>(ctx, Protection);
    register_blocking::<BlockDispenseEvent>(ctx, Protection);
    register_blocking::<BlockExplodeEvent>(ctx, Protection);
    register_blocking::<EntityExplodeEvent>(ctx, Protection);
    register_blocking::<TntPrimeEvent>(ctx, Protection);
    register_blocking::<BlockPistonExtendEvent>(ctx, Protection);
    register_blocking::<BlockPistonRetractEvent>(ctx, Protection);
}

macro_rules! cancel_if {
    ($event:ty, |$data:ident| $is_blocked:expr) => {
        impl EventHandler<$event> for Protection {
            async fn handle(&self, _server: Server, event: EventRef<'_, $event>) {
                let Some(mut $data) = read_event(&event) else {
                    return;
                };
                if $is_blocked {
                    $data.cancelled = true;
                    write_event(&event, $data);
                }
            }
        }
    };
}

cancel_if!(BlockBreakEvent, |data| data.player.as_ref().is_some_and(
    |player| denies(player, data.block_pos, TrustLevel::Build)
));
cancel_if!(BlockPlaceEvent, |data| denies(
    &data.player,
    data.block_pos,
    TrustLevel::Build
));
cancel_if!(PlayerBucketEmptyEvent, |data| denies(
    &data.player,
    data.block_pos,
    TrustLevel::Build
));
cancel_if!(PlayerBucketFillEvent, |data| denies(
    &data.player,
    data.block_pos,
    TrustLevel::Build
));
cancel_if!(SignChangeEvent, |data| denies(
    &data.player,
    data.block_pos,
    TrustLevel::Build
));
cancel_if!(PlayerBedEnterEvent, |data| denies(
    &data.player,
    data.bed_pos,
    TrustLevel::Access
));
cancel_if!(PlayerInteractEntityEvent, |data| matches!(
    data.action,
    EntityInteractionAction::Attack
        | EntityInteractionAction::Interact
        | EntityInteractionAction::InteractAt
) && data
    .player
    .get_world()
    .get_entity_by_id(data.entity_id)
    .is_some_and(|target| denies_harm(&data.player, &target)));
cancel_if!(PlayerInteractEvent, |data| match data.action {
    InteractAction::RightClickBlock => {
        let Some(pos) = data.clicked_pos else { return };
        let uses_item = data.player.is_sneaking() || !blocks::opens_when_used(&data.block);
        tools::handle_click(&data.player, pos).await
            || trust_to_use(&data.block).is_some_and(|level| denies(&data.player, pos, level))
            || (uses_item && denies_item_use(&data).await)
    }
    InteractAction::RightClickAir => denies_item_use(&data).await,
    InteractAction::LeftClickBlock => {
        let Some(pos) = data.clicked_pos else { return };
        blocks::moves_when_hit(&data.block) && denies(&data.player, pos, TrustLevel::Build)
    }
    InteractAction::LeftClickAir => false,
});

cancel_if!(BlockIgniteEvent, |data| state_read()
    .store
    .claim_at_any_world(data.block_pos.x, data.block_pos.z)
    .is_some());
cancel_if!(BlockBurnEvent, |data| {
    let world = data.target_world.get_dimension();
    state_read()
        .store
        .claim_at(&world, data.block_pos.x, data.block_pos.z)
        .is_some()
});
cancel_if!(TntPrimeEvent, |data| {
    let st = state_read();
    st.store
        .claim_at_any_world(data.block_pos.x, data.block_pos.z)
        .is_some_and(|claim| !st.store.explosions_allowed_for(claim))
});
cancel_if!(BlockFromToEvent, |data| liquid_blocked(
    &data.target_world,
    data.from_pos,
    data.to_pos
));
cancel_if!(BlockPistonExtendEvent, |data| piston_blocked(
    &data.target_world,
    data.block_pos,
    &data.direction,
    true,
    &data.blocks
));
cancel_if!(BlockPistonRetractEvent, |data| piston_blocked(
    &data.target_world,
    data.block_pos,
    &data.direction,
    false,
    &data.blocks
));

impl EventHandler<EntityDamageByEntityEvent> for Protection {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDamageByEntityEvent>) {
        let Some(mut data) = read_event(&event) else {
            return;
        };
        let attacker = match data.shooter_uuid {
            Some(shooter) => server.get_player_by_uuid(shooter),
            None => attacking_player(&server, data.damager_id),
        };
        if let Some(attacker) = attacker
            && let Some(target) = data.target_world.get_entity_by_id(data.entity_id)
            && denies_harm(&attacker, &target)
        {
            data.cancelled = true;
            write_event(&event, data);
        }
    }
}

impl EventHandler<VehicleDamageEvent> for Protection {
    async fn handle(&self, server: Server, event: EventRef<'_, VehicleDamageEvent>) {
        let Some(mut data) = read_event(&event) else {
            return;
        };
        if let Some(attacker) = data
            .attacker_id
            .and_then(|id| attacking_player(&server, id))
            && let Some(vehicle) = find_entity(&server, data.vehicle_id)
            && denies_harm(&attacker, &vehicle)
        {
            data.cancelled = true;
            write_event(&event, data);
        }
    }
}

impl EventHandler<ProjectileLaunchEvent> for Protection {
    async fn handle(&self, server: Server, event: EventRef<'_, ProjectileLaunchEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        if let Some(shooter) = data.shooter_id.and_then(|id| find_entity(&server, id)) {
            let shot = Shot {
                shooter: shooter.get_uuid(),
                at_epoch_s: now_epoch_s(),
            };
            state().shots.insert(data.entity_id, shot);
        }
    }
}

impl EventHandler<BlockDispenseEvent> for Protection {
    async fn handle(&self, server: Server, event: EventRef<'_, BlockDispenseEvent>) {
        let Some(mut data) = read_event(&event) else {
            return;
        };
        let worlds = server.get_all_worlds();
        if worlds
            .iter()
            .any(|world| dispenser_blocked(world, data.block_pos))
        {
            data.cancelled = true;
            write_event(&event, data);
        }
    }
}

impl EventHandler<BlockExplodeEvent> for Protection {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockExplodeEvent>) {
        let Some(mut data) = read_event(&event) else {
            return;
        };
        let world = data.target_world.get_dimension();
        if explosion_blocked(&world, data.block_pos.x, data.block_pos.z) {
            data.cancelled = true;
            write_event(&event, data);
        } else if spare_protected_blocks(&world, &mut data.affected_blocks) {
            write_event(&event, data);
        }
    }
}

impl EventHandler<EntityExplodeEvent> for Protection {
    async fn handle(&self, _server: Server, event: EventRef<'_, EntityExplodeEvent>) {
        let Some(mut data) = read_event(&event) else {
            return;
        };
        let world = data.target_world.get_dimension();
        let (x, _, z) = data.position;
        if explosion_blocked(&world, x.floor() as i32, z.floor() as i32) {
            data.cancelled = true;
            write_event(&event, data);
        } else if spare_protected_blocks(&world, &mut data.affected_blocks) {
            write_event(&event, data);
        }
    }
}

fn denies(player: &Player, pos: BlockPos, required: TrustLevel) -> bool {
    denies_in(&player.get_world(), player, pos, required)
}

fn denies_in(world: &World, player: &Player, pos: BlockPos, required: TrustLevel) -> bool {
    let uuid = player.get_id().to_string();
    let world = world.get_dimension();
    let owner_name = {
        let st = state_read();
        match st.store.claim_at(&world, pos.x, pos.z) {
            Some(claim) if !st.is_admin(&uuid) && !st.store.allows(claim, &uuid, required) => {
                claim.owner_name.clone()
            }
            _ => return false,
        }
    };
    messages::deny(player, &uuid, &owner_name);
    true
}

fn trust_to_use(block: &str) -> Option<TrustLevel> {
    match blocks::classify(block) {
        BlockClass::Container => Some(TrustLevel::Container),
        BlockClass::Access => Some(TrustLevel::Access),
        BlockClass::InteractBuild => Some(TrustLevel::Build),
        BlockClass::Plain => None,
    }
}

async fn denies_item_use(click: &Interaction) -> bool {
    let player = &click.player;
    let Some(item) = player.get_item_in_hand(click.hand) else {
        return false;
    };
    let Some(item_use) = blocks::item_use(&item.get_registry_key().await, &click.block) else {
        return false;
    };
    let mut affected = Vec::from_iter(click.clicked_pos);
    if let ItemUse::Places { on_water } = item_use {
        if let (Some(pos), Some(face)) = (click.clicked_pos, click.clicked_face) {
            affected.push(neighbor(pos, face));
        }
        if on_water && let Some(hit) = player.get_target_block_exact(ITEM_REACH, true) {
            affected.extend([hit.pos, neighbor(hit.pos, hit.face)]);
        }
    }
    affected
        .into_iter()
        .any(|pos| denies(player, pos, TrustLevel::Build))
}

fn neighbor(pos: BlockPos, face: BlockDirection) -> BlockPos {
    let (dx, dy, dz) = match face {
        BlockDirection::Down => (0, -1, 0),
        BlockDirection::Up => (0, 1, 0),
        BlockDirection::North => (0, 0, -1),
        BlockDirection::South => (0, 0, 1),
        BlockDirection::West => (-1, 0, 0),
        BlockDirection::East => (1, 0, 0),
    };
    BlockPos {
        x: pos.x + dx,
        y: pos.y + dy,
        z: pos.z + dz,
    }
}

fn denies_harm(attacker: &Player, target: &Entity) -> bool {
    if target.get_uuid().to_string() == attacker.get_id().to_string() {
        return false;
    }
    let (x, y, z) = target.get_position();
    let pos = BlockPos {
        x: x.floor() as i32,
        y: y.floor() as i32,
        z: z.floor() as i32,
    };
    denies_in(&target.get_world(), attacker, pos, TrustLevel::Container)
}

fn attacking_player(server: &Server, damager_id: i32) -> Option<Player> {
    let shooter = state_read().shots.get(&damager_id).map(|shot| shot.shooter);
    let attacker = match shooter {
        Some(shooter) => shooter,
        None => find_entity(server, damager_id)?.get_uuid(),
    };
    server.get_player_by_uuid(attacker)
}

fn find_entity(server: &Server, id: i32) -> Option<Entity> {
    server
        .get_all_worlds()
        .iter()
        .find_map(|world| world.get_entity_by_id(id))
}

fn top_level_claim_at(st: &PluginState, world: &str, x: i32, z: i32) -> Option<ClaimId> {
    st.store.claim_at(world, x, z).map(|c| c.top_level_id())
}

fn explosion_blocked(world: &str, x: i32, z: i32) -> bool {
    let st = state_read();
    if let Some(claim) = st.store.claim_at(world, x, z) {
        return !st.store.explosions_allowed_for(claim);
    }
    if st.cfg.block_explosions_in_wilderness {
        return true;
    }
    let radius = st.cfg.explosion_buffer_blocks as i32;
    radius > 0
        && st
            .store
            .claim_within(world, x, z, radius)
            .is_some_and(|claim| !st.store.explosions_allowed_for(claim))
}

fn spare_protected_blocks(world: &str, affected: &mut Vec<BlockPos>) -> bool {
    let st = state_read();
    let before = affected.len();
    affected.retain(|b| !st.store.explosion_proof(world, b.x, b.z));
    affected.len() != before
}

fn piston_blocked(
    world: &World,
    pos: BlockPos,
    direction: &str,
    extending: bool,
    blocks: &[BlockPos],
) -> bool {
    let world = world.get_dimension();
    let st = state_read();
    let claim_at = |x, z| top_level_claim_at(&st, &world, x, z);
    let moved = blocks.iter().map(|b| (b.x, b.z));
    piston::crosses_claim_border(pos.x, pos.z, direction, claim_at)
        || piston::drags_across_border(pos.x, pos.z, direction, extending, moved, claim_at)
}

fn dispenser_blocked(world: &World, pos: BlockPos) -> bool {
    let block = world.get_block_state(pos);
    if block.block_name != "dispenser" {
        return false;
    }
    let Some(facing) = property(&block, "facing") else {
        return false;
    };
    let world = world.get_dimension();
    let st = state_read();
    piston::dispenses_across_border(pos.x, pos.z, facing, |x, z| {
        top_level_claim_at(&st, &world, x, z)
    })
}

fn liquid_blocked(world: &World, from: BlockPos, to: BlockPos) -> bool {
    let dimension = world.get_dimension();
    if state_read()
        .store
        .claim_at(&dimension, to.x, to.z)
        .is_none()
    {
        return false;
    }
    let source_is_known = (from.x, from.y, from.z) != (to.x, to.y, to.z);
    let sources_by_liquid = if source_is_known {
        [vec![(from.x, from.z)], Vec::new()]
    } else {
        adjacent_liquids(world, to)
    };
    let st = state_read();
    sources_by_liquid
        .iter()
        .any(|sources| st.store.liquid_blocked(&dimension, to.x, to.z, sources))
}

fn adjacent_liquids(world: &World, pos: BlockPos) -> [Vec<(i32, i32)>; 2] {
    let (mut water, mut lava) = (Vec::new(), Vec::new());
    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 0, 1), (0, 0, -1), (0, 1, 0)] {
        let neighbor = BlockPos {
            x: pos.x + dx,
            y: pos.y + dy,
            z: pos.z + dz,
        };
        let block = world.get_block_state(neighbor);
        if block.block_name == "lava" {
            lava.push((neighbor.x, neighbor.z));
        } else if block.is_liquid || property(&block, "waterlogged") == Some("true") {
            water.push((neighbor.x, neighbor.z));
        }
    }
    [water, lava]
}

fn property<'a>(block: &'a BlockState, name: &str) -> Option<&'a str> {
    block
        .properties
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}
