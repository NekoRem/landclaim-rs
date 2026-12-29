use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::command::CommandNode;

use crate::perms;

use super::super::messages;
use super::super::state::{PluginState, state, state_read};
use super::{
    Call, CommandResult, Handler, Run, Standing, Usage, command, integer_argument, word_argument,
};

const MAX_ADJUSTMENT: i32 = 1_000_000;

pub async fn register(ctx: &Context) {
    let amount = integer_argument("amount", -MAX_ADJUSTMENT, MAX_ADJUSTMENT);
    let add_blocks = CommandNode::literal("addblocks")
        .then(word_argument("player").then(amount.execute(Handler(AddBlocks))));
    let delete_all =
        CommandNode::literal("deleteall").then(word_argument("player").execute(Handler(DeleteAll)));
    let admin = command("claimadmin", "Land claim admin tools")
        .then(CommandNode::literal("ignore").execute(Handler(ToggleIgnore)))
        .then(CommandNode::literal("delete").execute(Handler(Delete)))
        .then(CommandNode::literal("info").execute(Handler(Info)))
        .then(delete_all)
        .then(add_blocks)
        .execute(Handler(Usage(
            "/claimadmin <ignore|delete|info|deleteall <player>|addblocks <player> <amount>>",
        )));
    ctx.register_command(admin, perms::ADMIN.to_string()).await;
}

struct ToggleIgnore;

impl Run for ToggleIgnore {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        let uuid = player.get_id().to_string();
        let is_ignoring = {
            let mut st = state();
            let was_ignoring = st.admin_ignore.remove(&uuid);
            if !was_ignoring {
                st.admin_ignore.insert(uuid);
            }
            !was_ignoring
        };
        messages::ok(
            &player,
            if is_ignoring {
                "Admin ignore ON — you now bypass claim protection."
            } else {
                "Admin ignore OFF."
            },
        );
        Ok(())
    }
}

struct Delete;

impl Run for Delete {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let id = {
            let mut st = state();
            let id = here.claim(&st)?.id;
            st.remove_claims(&[id]);
            id
        };
        messages::ok(&here.player, &format!("Deleted claim #{id}."));
        Ok(())
    }
}

struct Info;

impl Run for Info {
    async fn run(&self, call: &Call) -> CommandResult {
        let here = call.standing()?;
        let text = describe_claim(&state_read(), &here)?;
        messages::info(&here.player, &text);
        Ok(())
    }
}

fn describe_claim(st: &PluginState, here: &Standing) -> Result<String, String> {
    let claim = here.claim(st)?;
    let mut text = format!(
        "Claim #{} owner {} ({}) — {} ({},{})..({},{}) trusts={}",
        claim.id,
        claim.owner_name,
        claim.owner,
        claim.world,
        claim.min_x,
        claim.min_z,
        claim.max_x,
        claim.max_z,
        claim.trusts.len()
    );
    if let Some(parent_id) = claim.parent_id {
        text.push_str(&format!(" parent=#{parent_id}"));
    }
    if claim.inherit_nothing {
        text.push_str(" inherit_nothing");
    }
    let children = st.store.children_of(claim.id).len();
    if children > 0 {
        text.push_str(&format!(" children={children}"));
    }
    Ok(text)
}

struct DeleteAll;

impl Run for DeleteAll {
    async fn run(&self, call: &Call) -> CommandResult {
        let target = call.word("player")?;
        let online_uuid = online_uuid(call, &target);
        let count = {
            let mut st = state();
            let ids: Vec<_> = st
                .store
                .claims
                .values()
                .filter(|c| match &online_uuid {
                    Some(uuid) => c.is_owner(uuid),
                    None => c.owner_name.eq_ignore_ascii_case(&target),
                })
                .map(|c| c.id)
                .collect();
            st.remove_claims(&ids);
            ids.len()
        };
        call.reply(&format!("Deleted {count} claim(s) owned by {target}."));
        Ok(())
    }
}

struct AddBlocks;

impl Run for AddBlocks {
    async fn run(&self, call: &Call) -> CommandResult {
        let target = call.word("player")?;
        let amount = i64::from(call.integer("amount")?);
        let online_uuid = online_uuid(call, &target);
        let total = {
            let mut st = state();
            online_uuid
                .or_else(|| known_uuid(&st, &target))
                .and_then(|uuid| st.adjust_blocks(&uuid, amount))
                .ok_or_else(|| format!("No player data found for '{target}'."))?
        };
        call.reply(&format!(
            "Adjusted {target}'s claim blocks by {amount} (now {total} earned)."
        ));
        Ok(())
    }
}

fn online_uuid(call: &Call, name: &str) -> Option<String> {
    call.server
        .get_player_by_name(name)
        .map(|player| player.get_id().to_string())
}

fn known_uuid(st: &PluginState, name: &str) -> Option<String> {
    st.players
        .players
        .iter()
        .find(|(_, player)| player.name.eq_ignore_ascii_case(name))
        .map(|(uuid, _)| uuid.clone())
}
