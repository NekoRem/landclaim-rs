use pumpkin_plugin_api::common::NamedColor;
use pumpkin_plugin_api::player::Player;
use pumpkin_plugin_api::text::TextComponent;

use crate::model::{Claim, ClaimError, MAX_AREA, MAX_SIDE, MIN_AREA, MIN_SIDE};

use super::state::{now_epoch_s, state};

const DENIAL_INTERVAL_S: u64 = 2;

pub fn colored(text: &str, color: NamedColor) -> TextComponent {
    TextComponent::text(text).color_named(color)
}

pub fn info(player: &Player, text: &str) {
    player.send_system_message(colored(text, NamedColor::Gray), false);
}

pub fn ok(player: &Player, text: &str) {
    player.send_system_message(colored(text, NamedColor::Green), false);
}

pub fn deny(player: &Player, uuid: &str, owner_name: &str) {
    if denial_is_due(uuid) {
        let text = format!("That area is claimed by {owner_name}.");
        player.send_system_message(colored(&text, NamedColor::Red), false);
    }
}

fn denial_is_due(uuid: &str) -> bool {
    let now = now_epoch_s();
    let mut st = state();
    let last = st.last_msg.get(uuid).copied().unwrap_or(0);
    let due = now.saturating_sub(last) >= DENIAL_INTERVAL_S;
    if due {
        st.last_msg.insert(uuid.to_string(), now);
    }
    due
}

pub fn dimensions(claim: &Claim) -> String {
    format!(
        "{}x{} ({} blocks)",
        claim.width(),
        claim.length(),
        claim.area()
    )
}

pub fn plot_suffix(claim: &Claim) -> &'static str {
    if claim.is_subdivision() {
        " (plot)"
    } else {
        ""
    }
}

pub fn claim_error(error: &ClaimError) -> String {
    match error {
        ClaimError::TooSmall { width, length } => format!(
            "That area is too small ({width}x{length}). Claims need sides of at least {MIN_SIDE} and {MIN_AREA} total blocks."
        ),
        ClaimError::TooBig { width, length } => format!(
            "That area is too large ({width}x{length}). Claims allow sides up to {MAX_SIDE} and {MAX_AREA} total blocks."
        ),
        ClaimError::Overlaps { other_owner } => {
            format!("That area overlaps a claim owned by {other_owner}.")
        }
        ClaimError::TooMany { limit } => format!(
            "You have reached your claim limit ({limit}). Use /abandonclaim to free one first."
        ),
        ClaimError::NotFound => "That claim no longer exists.".to_string(),
        ClaimError::InsufficientBlocks { needed, available } => format!(
            "Not enough claim blocks: that needs {needed}, you have {available}. You earn more by playing (see /claimblocks)."
        ),
        ClaimError::OutsideParent => "A subdivision must stay inside its parent claim.".to_string(),
    }
}
