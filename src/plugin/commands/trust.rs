use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::player::Player;

use crate::model::{Claim, TrustLevel};
use crate::perms;

use super::super::messages;
use super::super::state::{PluginState, state, state_read};
use super::{
    Call, CommandResult, Handler, Run, Standing, register_simple, register_with_argument,
    word_argument,
};

const PUBLIC: &str = "public";

pub async fn register(ctx: &Context) {
    register_with_argument(
        ctx,
        "trust",
        "Trust a player in the claim you are standing in",
        perms::TRUST,
        "/trust <player> [access|container|build|manage]",
        word_argument("player")
            .then(word_argument("level").execute(Handler(Trust { has_level: true })))
            .execute(Handler(Trust { has_level: false })),
    )
    .await;
    register_with_argument(
        ctx,
        "untrust",
        "Remove a player's trust in the claim you are standing in",
        perms::UNTRUST,
        "/untrust <player>",
        word_argument("player").execute(Handler(Untrust)),
    )
    .await;
    register_simple(
        ctx,
        "trustlist",
        "Show trust entries for the claim you are standing in",
        perms::TRUSTLIST,
        TrustList,
    )
    .await;
}

struct Target {
    key: String,
    name: String,
    player: Option<Player>,
}

impl Target {
    fn from_argument(call: &Call) -> Result<Self, String> {
        let name = call.word("player")?;
        if name.eq_ignore_ascii_case(PUBLIC) {
            return Ok(Self {
                key: PUBLIC.to_string(),
                name: PUBLIC.to_string(),
                player: None,
            });
        }
        let player = call.online_player(&name)?;
        Ok(Self {
            key: player.get_id().to_string(),
            name: player.get_name(),
            player: Some(player),
        })
    }
}

fn managed_claim<'a>(st: &'a PluginState, here: &Standing) -> Result<&'a Claim, String> {
    let claim = here.claim(st)?;
    if !st.store.allows(claim, &here.uuid, TrustLevel::Manage) {
        return Err("You need Manage trust to change this claim.".to_string());
    }
    Ok(claim)
}

fn change_claim<T>(here: &Standing, change: impl FnOnce(&mut Claim) -> T) -> Result<T, String> {
    let mut st = state();
    let id = managed_claim(&st, here)?.id;
    st.dirty = true;
    let claim = st
        .store
        .claims
        .get_mut(&id)
        .ok_or("That claim no longer exists.")?;
    Ok(change(claim))
}

struct Trust {
    has_level: bool,
}

impl Run for Trust {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let level = if self.has_level {
            TrustLevel::parse(&call.word("level")?)
                .ok_or("Unknown trust level. Use access, container, build, or manage.")?
        } else {
            TrustLevel::Build
        };
        let target = Target::from_argument(call)?;
        change_claim(&here, |claim| {
            claim.trusts.insert(target.key.clone(), level)
        })?;

        let level = level.name();
        messages::ok(
            &here.player,
            &format!("Granted {level} trust to {}.", target.name),
        );
        if let Some(player) = target.player {
            messages::info(
                &player,
                &format!(
                    "{} granted you {level} trust in their claim.",
                    here.player.get_name()
                ),
            );
        }
        Ok(())
    }
}

struct Untrust;

impl Run for Untrust {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let target = call.word("player")?;
        let trusted = {
            let st = state_read();
            st.players.find_trusted(managed_claim(&st, &here)?, &target)
        };
        match trusted.as_slice() {
            [] => messages::info(&here.player, &format!("{target} has no trust here.")),
            [key] => {
                change_claim(&here, |claim| claim.trusts.remove(key))?;
                messages::ok(&here.player, &format!("Removed {target}'s trust."));
            }
            _ => {
                return Err(format!(
                    "More than one trusted player was last seen as {target}. Use the ID shown by /trustlist instead of the name."
                ));
            }
        }
        Ok(())
    }
}

struct TrustList;

impl Run for TrustList {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let (owner_name, trusts) = {
            let st = state_read();
            let claim = here.claim(&st)?;
            let trusts: Vec<_> = claim
                .trusts
                .iter()
                .map(|(key, level)| (key.clone(), display_name(&st, key), *level))
                .collect();
            (claim.owner_name.clone(), trusts)
        };
        messages::info(&here.player, &format!("owner: {owner_name}"));
        if trusts.is_empty() {
            messages::info(&here.player, "(no additional trust)");
        }
        for (key, name, level) in trusts {
            messages::info(&here.player, &format!("{}: {name} ({key})", level.name()));
        }
        Ok(())
    }
}

fn display_name(st: &PluginState, key: &str) -> String {
    st.players
        .players
        .get(key)
        .map_or_else(|| key.to_string(), |player| player.name.clone())
}
