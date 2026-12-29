use std::sync::OnceLock;

use pumpkin_plugin_api::Server;
use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::player::Player;
use pumpkin_plugin_api::world::{World, block_state_to_info, resolve_block_state};

use crate::border::border_points;
use crate::model::Claim;

use super::state::{VizSession, now_epoch_s, state};

const MAX_HEIGHT_DIFFERENCE: i32 = 24;
const GROUND_SCAN_DEPTH: i32 = 24;
const MAX_MARKERS: usize = 128;
const LIFETIME_S: u64 = 30;
const RANGE: i32 = 64;

type PlacedState = (i32, i32, i32, u16);

struct Markers {
    corner: u16,
    edge: u16,
}

fn markers() -> Option<&'static Markers> {
    static MARKERS: OnceLock<Option<Markers>> = OnceLock::new();
    MARKERS
        .get_or_init(|| {
            let resolved = resolve_block_state("glowstone", &[])
                .zip(resolve_block_state("gold_block", &[]))
                .map(|(corner, edge)| Markers { corner, edge });
            if resolved.is_none() {
                tracing::error!(
                    "LandClaim could not resolve the glowstone/gold_block border markers; \
                     phantom-block claim borders are disabled"
                );
            }
            resolved
        })
        .as_ref()
}

pub fn show_border(player: &Player, claim: &Claim) {
    if player.as_java().is_none() {
        return;
    }
    let Some(markers) = markers() else {
        return;
    };
    let uuid = player.get_id().to_string();
    let now = now_epoch_s();
    let (x, y, z) = player.get_position();
    let origin = (x.floor() as i32, z.floor() as i32);

    let previous = {
        let mut st = state();
        let is_current = st.active_viz.get(&uuid).is_some_and(|session| {
            session.claim_id == claim.id
                && session.expires_at > now
                && is_within(session.origin, origin, RANGE / 2)
        });
        if is_current {
            return;
        }
        st.active_viz.remove(&uuid)
    };
    if let Some(session) = previous {
        send_states(player, session.blocks);
    }

    let (real, fake) = place_markers(
        &player.get_world(),
        claim,
        origin,
        y.floor() as i32,
        markers,
    );
    send_states(player, fake);
    state().active_viz.insert(
        uuid,
        VizSession {
            claim_id: claim.id,
            expires_at: now + LIFETIME_S,
            origin,
            blocks: real,
        },
    );
}

fn place_markers(
    world: &World,
    claim: &Claim,
    origin: (i32, i32),
    player_y: i32,
    markers: &Markers,
) -> (Vec<PlacedState>, Vec<PlacedState>) {
    let mut points = border_points(claim);
    points.retain(|&(x, z, _)| is_within((x, z), origin, RANGE));
    points.sort_by_key(|&(x, z, _)| distance_squared((x, z), origin));

    points
        .into_iter()
        .filter(|&(x, z, _)| world.get_chunk(x >> 4, z >> 4).is_some())
        .filter_map(|(x, z, is_corner)| Some((x, ground_y(world, x, z)?, z, is_corner)))
        .filter(|&(_, y, _, _)| (y - player_y).abs() <= MAX_HEIGHT_DIFFERENCE)
        .take(MAX_MARKERS)
        .map(|(x, y, z, is_corner)| {
            let real = world.get_block_state_id(BlockPos { x, y, z });
            let fake = if is_corner {
                markers.corner
            } else {
                markers.edge
            };
            ((x, y, z, real), (x, y, z, fake))
        })
        .unzip()
}

fn ground_y(world: &World, x: i32, z: i32) -> Option<i32> {
    let top = world.get_top_block_y(x, z);
    (top - GROUND_SCAN_DEPTH..=top).rev().find(|&y| {
        let block = world.get_block_state(BlockPos { x, y, z });
        block.is_solid && !block.is_liquid && block.is_full_cube && !is_tree(block.id)
    })
}

fn is_tree(state_id: u16) -> bool {
    block_state_to_info(state_id).is_some_and(|info| {
        ["_leaves", "_log", "_wood"]
            .iter()
            .any(|suffix| info.name.ends_with(suffix))
    })
}

fn is_within(a: (i32, i32), b: (i32, i32), distance: i32) -> bool {
    distance_squared(a, b) <= i64::from(distance).pow(2)
}

fn distance_squared(a: (i32, i32), b: (i32, i32)) -> i64 {
    let dx = i64::from(a.0) - i64::from(b.0);
    let dz = i64::from(a.1) - i64::from(b.1);
    dx * dx + dz * dz
}

pub fn revert_due(server: &Server) {
    let now = now_epoch_s();
    let due: Vec<(String, VizSession)> = state()
        .active_viz
        .extract_if(|_, session| session.expires_at <= now)
        .collect();
    for (uuid, session) in due {
        let player =
            pumpkin_plugin_api::uuid::parse(&uuid).and_then(|id| server.get_player_by_uuid(id));
        if let Some(player) = player {
            send_states(&player, session.blocks);
        }
    }
}

fn send_states(player: &Player, states: Vec<PlacedState>) {
    for (x, y, z, state_id) in states {
        player.send_block_change(BlockPos { x, y, z }, state_id);
    }
}
