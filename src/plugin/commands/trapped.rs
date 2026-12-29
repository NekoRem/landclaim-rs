use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::world::World;

use crate::model::{Rect, TrustLevel};
use crate::perms;

use super::super::messages;
use super::super::state::{now_epoch_s, state, state_read};
use super::{Call, CommandResult, Run, Standing, register_simple};

const DISTANCES_PAST_BORDER: [i32; 2] = [2, 5];
const OFFSETS_ALONG_BORDER: [i32; 3] = [0, -4, 4];

pub async fn register(ctx: &Context) {
    register_simple(
        ctx,
        "trapped",
        "Teleport out of a claim you are stuck in",
        perms::TRAPPED,
        Trapped,
    )
    .await;
}

struct Trapped;

impl Run for Trapped {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let now = now_epoch_s();
        let rect = trapping_rect(&here)?;
        let wait = state_read().trapped_wait(&here.uuid, now);
        if wait > 0 {
            return Err(format!(
                "You can use /trapped again in {}m {}s.",
                wait / 60,
                wait % 60
            ));
        }

        let world = here.player.get_world();
        let exits = exits(rect, here.x, here.z);
        let safe_ground = exits
            .iter()
            .map(|exit| ground_at(&world, *exit))
            .find(|ground| is_safe(&world, *ground));
        let ground = safe_ground.unwrap_or_else(|| ground_at(&world, exits[0]));

        state().last_trapped.insert(here.uuid, now);
        let destination = (
            f64::from(ground.x) + 0.5,
            f64::from(ground.y + 1),
            f64::from(ground.z) + 0.5,
        );
        here.player.teleport(destination, None, None, world).await;
        if safe_ground.is_some() {
            messages::ok(&here.player, "Teleported out of the claim.");
        } else {
            messages::info(
                &here.player,
                "Teleported out of the claim — no clearly safe ground nearby, watch your step!",
            );
        }
        Ok(())
    }
}

fn trapping_rect(here: &Standing) -> Result<Rect, String> {
    let st = state_read();
    let claim = here.claim(&st)?;
    if st.store.allows(claim, &here.uuid, TrustLevel::Build) {
        return Err("You can build here — you are not trapped.".to_string());
    }
    let top_level = st.store.claims.get(&claim.top_level_id()).unwrap_or(claim);
    Ok(top_level.rect())
}

fn exits(rect: Rect, x: i32, z: i32) -> Vec<(i32, i32)> {
    let mut edges = [
        (x - rect.min_x, (rect.min_x, z), (-1_i32, 0_i32)),
        (rect.max_x - x, (rect.max_x, z), (1, 0)),
        (z - rect.min_z, (x, rect.min_z), (0, -1)),
        (rect.max_z - z, (x, rect.max_z), (0, 1)),
    ];
    edges.sort_by_key(|(distance, ..)| *distance);

    let mut exits = Vec::new();
    for (_, (edge_x, edge_z), (dx, dz)) in edges {
        for past in DISTANCES_PAST_BORDER {
            for along in OFFSETS_ALONG_BORDER {
                exits.push((
                    edge_x + dx * past + dz.abs() * along,
                    edge_z + dz * past + dx.abs() * along,
                ));
            }
        }
    }
    exits
}

fn ground_at(world: &World, (x, z): (i32, i32)) -> BlockPos {
    BlockPos {
        x,
        y: world.get_top_block_y(x, z),
        z,
    }
}

fn is_safe(world: &World, ground: BlockPos) -> bool {
    let block = world.get_block_state(ground);
    let is_air = |height| {
        let y = ground.y + height;
        world.get_block_state(BlockPos { y, ..ground }).is_air
    };
    block.is_solid && !block.is_liquid && is_air(1) && is_air(2)
}
