use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::command::CommandNode;

use crate::claiming::{RADIUS_MAX, RADIUS_MIN};
use crate::model::{Claim, ClaimError, Rect};
use crate::perms;

use super::super::state::{PluginState, state, state_read};
use super::super::{messages, viz};
use super::{
    Call, CommandResult, Handler, Run, command, integer_argument, register_simple,
    register_with_argument, word_argument,
};

pub async fn register(ctx: &Context) {
    let radius = CommandNode::literal("radius")
        .then(integer_argument("radius", RADIUS_MIN, RADIUS_MAX).execute(Handler(ClaimRadius)));
    let claim = command("claim", "Manage land claims")
        .then(radius)
        .execute(Handler(ClaimCount));
    ctx.register_command(claim, perms::CLAIM.to_string()).await;

    register_simple(
        ctx,
        "abandonclaim",
        "Abandon the claim you are standing in",
        perms::ABANDON,
        Abandon,
    )
    .await;
    register_simple(
        ctx,
        "abandonallclaims",
        "Abandon ALL of your claims",
        perms::ABANDON,
        AbandonAll,
    )
    .await;
    register_simple(
        ctx,
        "claimlist",
        "List your claims",
        perms::CLAIMLIST,
        ClaimList,
    )
    .await;
    register_simple(
        ctx,
        "claimexplosions",
        "Toggle whether explosions may damage blocks in the claim you are standing in",
        perms::CLAIMEXPLOSIONS,
        ToggleExplosions,
    )
    .await;
    register_with_argument(
        ctx,
        "transferclaim",
        "Transfer the claim you are standing in to another player",
        perms::TRANSFER,
        "/transferclaim <player>",
        word_argument("player").execute(Handler(Transfer)),
    )
    .await;
}

struct ClaimCount;

impl Run for ClaimCount {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        let uuid = player.get_id().to_string();
        let count = state_read().store.top_level_claims_of(&uuid).len();
        messages::info(
            &player,
            &format!("You own {count} claim(s). Run /landclaim to see every command."),
        );
        Ok(())
    }
}

struct ClaimRadius;

impl Run for ClaimRadius {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let rect = Rect::around(here.x, here.z, call.integer("radius")?);
        let name = here.player.get_name();
        let claim = state()
            .create_claim(&here.world, &here.uuid, &name, rect)
            .map_err(|e| messages::claim_error(&e))?;
        messages::ok(
            &here.player,
            &format!("Claim created: {}.", messages::dimensions(&claim)),
        );
        viz::show_border(&here.player, &claim);
        Ok(())
    }
}

struct Abandon;

impl Run for Abandon {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let (is_subdivision, children) = {
            let mut st = state();
            let claim = here.owned_claim(&st)?;
            let (id, is_subdivision) = (claim.id, claim.is_subdivision());
            let children = st.store.children_of(id).len();
            st.remove_claims(&[id]);
            (is_subdivision, children)
        };
        let text = match children {
            _ if is_subdivision => "Subdivision abandoned.".to_string(),
            0 => "Claim abandoned.".to_string(),
            n => format!("Claim abandoned, along with {n} subdivision(s)."),
        };
        messages::ok(&here.player, &text);
        Ok(())
    }
}

struct AbandonAll;

impl Run for AbandonAll {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        let uuid = player.get_id().to_string();
        let count = {
            let mut st = state();
            let ids: Vec<_> = st.store.claims_of(&uuid).iter().map(|c| c.id).collect();
            st.remove_claims(&ids);
            ids.len()
        };
        if count == 0 {
            messages::info(&player, "You have no claims to abandon.");
        } else {
            messages::ok(&player, &format!("Abandoned {count} claim(s)."));
        }
        Ok(())
    }
}

struct ClaimList;

impl Run for ClaimList {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        let lines = describe_claims(&state_read(), &player.get_id().to_string());
        if lines.is_empty() {
            messages::info(&player, "You have no claims.");
        }
        for line in lines {
            messages::info(&player, &line);
        }
        Ok(())
    }
}

fn describe_claims(st: &PluginState, uuid: &str) -> Vec<String> {
    let claims = st.store.top_level_claims_of(uuid);
    if claims.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![format!("You have {} claim(s):", claims.len())];
    for claim in claims {
        lines.push(format!(
            "#{} {} {}",
            claim.id,
            claim.world,
            describe_area(claim)
        ));
        for child in st.store.children_of(claim.id) {
            lines.push(format!("  \u{2514} #{} {}", child.id, describe_area(child)));
        }
    }
    lines
}

fn describe_area(claim: &Claim) -> String {
    format!(
        "({},{})..({},{}) {}x{}",
        claim.min_x,
        claim.min_z,
        claim.max_x,
        claim.max_z,
        claim.width(),
        claim.length()
    )
}

struct ToggleExplosions;

impl Run for ToggleExplosions {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let allowed = {
            let mut st = state();
            let id = here.owned_claim(&st)?.top_level_id();
            let claim = st
                .store
                .claims
                .get_mut(&id)
                .ok_or("That claim no longer exists.")?;
            claim.explosions_allowed = !claim.explosions_allowed;
            let allowed = claim.explosions_allowed;
            st.dirty = true;
            allowed
        };
        messages::ok(
            &here.player,
            if allowed {
                "Explosions may now damage blocks in this claim."
            } else {
                "Explosions can no longer damage blocks in this claim."
            },
        );
        Ok(())
    }
}

struct Transfer;

impl Run for Transfer {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let new_owner = call.online_player(&call.word("player")?)?;
        let new_owner_uuid = new_owner.get_id().to_string();
        let new_owner_name = new_owner.get_name();
        let id = {
            let mut st = state();
            let claim = here.owned_claim(&st)?;
            if claim.is_owner(&new_owner_uuid) {
                return Err(format!("{new_owner_name} already owns this claim."));
            }
            let id = claim.top_level_id();
            let budget = st.budget_for(&new_owner_uuid);
            st.store
                .transfer(id, &new_owner_uuid, &new_owner_name, budget)
                .map_err(|e| transfer_error(&e, &new_owner_name))?;
            st.dirty = true;
            id
        };
        messages::ok(
            &here.player,
            &format!("Claim #{id} transferred to {new_owner_name}."),
        );
        messages::ok(
            &new_owner,
            &format!("{} transferred claim #{id} to you.", here.player.get_name()),
        );
        Ok(())
    }
}

fn transfer_error(error: &ClaimError, new_owner: &str) -> String {
    match error {
        ClaimError::TooMany { limit } => {
            format!("{new_owner} has already reached the claim limit ({limit}).")
        }
        ClaimError::InsufficientBlocks { needed, available } => format!(
            "{new_owner} doesn't have enough claim blocks: this claim needs {needed}, they have {available}."
        ),
        other => messages::claim_error(other),
    }
}
