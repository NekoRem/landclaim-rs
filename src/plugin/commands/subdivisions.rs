use pumpkin_plugin_api::Context;

use crate::claiming::ShovelMode;
use crate::model::{ClaimId, TrustLevel};
use crate::perms;

use super::super::messages;
use super::super::state::{PluginState, state};
use super::{Call, CommandResult, Run, Standing, register_simple};

pub async fn register(ctx: &Context) {
    register_simple(
        ctx,
        "subdivideclaims",
        "Switch the golden shovel to subdivision mode",
        perms::SUBDIVIDE,
        SetShovelMode(ShovelMode::Subdivide),
    )
    .await;
    register_simple(
        ctx,
        "basicclaims",
        "Switch the golden shovel back to normal claiming",
        perms::SUBDIVIDE,
        SetShovelMode(ShovelMode::Basic),
    )
    .await;
    register_simple(
        ctx,
        "restrictsubclaim",
        "Toggle whether the subdivision you stand in inherits the parent's trust",
        perms::SUBDIVIDE,
        ToggleInheritance,
    )
    .await;
}

struct SetShovelMode(ShovelMode);

impl Run for SetShovelMode {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        state()
            .shovel_mode
            .insert(player.get_id().to_string(), self.0);
        messages::ok(
            &player,
            match self.0 {
                ShovelMode::Subdivide => {
                    "Subdivision mode ON — right-click inside a claim you own to carve out a plot. \
                     Right-click a corner to resize. Use /basicclaims to switch back."
                }
                ShovelMode::Basic => {
                    "Basic claim mode — the golden shovel now creates and resizes normal claims."
                }
            },
        );
        Ok(())
    }
}

struct ToggleInheritance;

impl Run for ToggleInheritance {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let is_restricted = {
            let mut st = state();
            let id = managed_subdivision(&st, &here)?;
            let claim = st
                .store
                .claims
                .get_mut(&id)
                .ok_or("That subdivision no longer exists.")?;
            claim.inherit_nothing = !claim.inherit_nothing;
            let is_restricted = claim.inherit_nothing;
            st.dirty = true;
            is_restricted
        };
        messages::ok(
            &here.player,
            if is_restricted {
                "This subdivision no longer inherits trust from its parent — only its own trust (and the owner) apply."
            } else {
                "This subdivision inherits trust from its parent claim again."
            },
        );
        Ok(())
    }
}

fn managed_subdivision(st: &PluginState, here: &Standing) -> Result<ClaimId, String> {
    let claim = here.claim(st)?;
    if !claim.is_subdivision() {
        return Err(
            "You are not standing in a subdivision. Stand inside a plot you carved out."
                .to_string(),
        );
    }
    if st.store.allows(claim, &here.uuid, TrustLevel::Manage) || st.is_admin(&here.uuid) {
        Ok(claim.id)
    } else {
        Err("You need Manage trust to change this subdivision.".to_string())
    }
}
