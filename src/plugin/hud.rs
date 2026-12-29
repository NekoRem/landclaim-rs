use pumpkin_plugin_api::common::{Hand, NamedColor};
use pumpkin_plugin_api::events::{EventHandler, PlayerMoveEvent};
use pumpkin_plugin_api::{Context, EventRef, Server};

use crate::blocks;
use crate::claiming::PendingAction;
use crate::model::Claim;

use super::events::{read_event, register_observer};
use super::messages::{colored, plot_suffix};
use super::state::{PluginState, now_epoch_s, state_read};
use super::viz;

struct Hud;

type Text = (String, NamedColor);

struct Position<'a> {
    world: &'a str,
    uuid: &'a str,
    x: i32,
    z: i32,
}

pub fn register_all(ctx: &Context) {
    register_observer::<PlayerMoveEvent>(ctx, Hud);
}

impl EventHandler<PlayerMoveEvent> for Hud {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerMoveEvent>) {
        let Some(data) = read_event(&event) else {
            return;
        };
        let from = block_column(data.from_position);
        let to = block_column(data.to_position);
        if from == to {
            return;
        }

        let player = &data.player;
        let held_item = match player.get_item_in_hand(Hand::Right) {
            Some(item) => item.get_registry_key().await,
            None => String::new(),
        };
        let holds_shovel = blocks::is_claim_tool(&held_item);
        let holds_tool = holds_shovel || blocks::is_inspect_tool(&held_item);
        let position = Position {
            world: &player.get_world().get_dimension(),
            uuid: &player.get_id().to_string(),
            x: to.0,
            z: to.1,
        };

        let (text, claim) = {
            let st = state_read();
            if holds_tool {
                let claim = st.store.claim_at(position.world, position.x, position.z);
                let mut text = describe_position(&st, claim, position.uuid);
                if holds_shovel {
                    text.0.push_str(&describe_selection(&st, &position));
                }
                (Some(text), claim.cloned())
            } else {
                (describe_crossing(&st, &position, from), None)
            }
        };
        if let Some((text, color)) = text {
            player.show_actionbar(colored(&text, color));
        }
        if let Some(claim) = claim {
            viz::show_border(player, &claim);
        }
    }
}

fn block_column((x, _, z): (f64, f64, f64)) -> (i32, i32) {
    (x.floor() as i32, z.floor() as i32)
}

fn describe_crossing(st: &PluginState, to: &Position<'_>, from: (i32, i32)) -> Option<Text> {
    let left = st.store.claim_at(to.world, from.0, from.1);
    let Some(entered) = st.store.claim_at(to.world, to.x, to.z) else {
        return left.map(|claim| {
            let plot = plot_suffix(claim);
            (
                format!("Leaving {}'s claim{plot}", claim.owner_name),
                NamedColor::Gray,
            )
        });
    };
    let was_already_inside =
        left.is_some_and(|c| c.id == entered.id || c.parent_id == Some(entered.id));
    if was_already_inside {
        return None;
    }
    let plot = plot_suffix(entered);
    Some(if entered.is_owner(to.uuid) {
        (format!("Entering your claim{plot}"), NamedColor::Green)
    } else {
        (
            format!("Entering {}'s claim{plot}", entered.owner_name),
            NamedColor::Gold,
        )
    })
}

fn describe_position(st: &PluginState, claim: Option<&Claim>, uuid: &str) -> Text {
    let Some(claim) = claim else {
        return ("Wilderness".to_string(), NamedColor::Gray);
    };
    let plot = plot_suffix(claim);
    let bounds = format!(
        "({},{}) \u{2192} ({},{})",
        claim.min_x, claim.min_z, claim.max_x, claim.max_z
    );
    if claim.is_owner(uuid) {
        return (format!("Your claim{plot} {bounds}"), NamedColor::Green);
    }
    let trust = st
        .store
        .effective_trust(claim, uuid)
        .map_or("no trust", |level| level.name());
    (
        format!("{}'s claim{plot} {bounds} [{trust}]", claim.owner_name),
        NamedColor::Gold,
    )
}

fn describe_selection(st: &PluginState, position: &Position<'_>) -> String {
    let Some(selection) = st
        .pending
        .get(position.uuid, now_epoch_s())
        .filter(|s| s.world == position.world)
    else {
        return String::new();
    };
    let (x, z) = (selection.x, selection.z);
    match selection.action {
        PendingAction::NewClaim => format!(" \u{2502} corner A ({x},{z})"),
        PendingAction::NewChild(_) => format!(" \u{2502} plot corner A ({x},{z})"),
        PendingAction::Resize(id) => format!(" \u{2502} resizing #{id}"),
    }
}
