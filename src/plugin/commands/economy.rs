use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::player::Player;
use pvault_proto::AccountId;

use crate::perms;
use crate::pvault::{self, Currency, Failure};

use super::super::state::{PluginState, now_epoch_s, state, state_read};
use super::super::{messages, pvault_ipc};
use super::{
    Call, CommandResult, Handler, Run, integer_argument, register_simple, register_with_argument,
};

pub async fn register(ctx: &Context) {
    let max_amount = i32::try_from(state_read().cfg.max_purchase_blocks)
        .unwrap_or(i32::MAX)
        .max(1);
    register_simple(
        ctx,
        "claimblocks",
        "Show your claim-block balance",
        perms::CLAIMLIST,
        ClaimBlocks,
    )
    .await;
    register_with_argument(
        ctx,
        "buyclaimblocks",
        "Buy claim blocks with server currency (PVault)",
        perms::BUY,
        "/buyclaimblocks <amount>",
        integer_argument("amount", 1, max_amount).execute(Handler(Buy)),
    )
    .await;
    register_with_argument(
        ctx,
        "sellclaimblocks",
        "Sell claim blocks for server currency (PVault)",
        perms::SELL,
        "/sellclaimblocks <amount>",
        integer_argument("amount", 1, max_amount).execute(Handler(Sell)),
    )
    .await;
}

struct ClaimBlocks;

impl Run for ClaimBlocks {
    async fn run(&self, call: &Call) -> CommandResult {
        let player = call.player()?;
        let uuid = player.get_id().to_string();
        let (accrued, used, cfg) = {
            let st = state_read();
            (
                st.players.accrued_blocks(&uuid),
                st.store.used_blocks(&uuid),
                st.cfg.clone(),
            )
        };
        messages::info(
            &player,
            &format!(
                "Claim blocks: {} available ({accrued} earned, {used} used by your claims). You earn {}/hour of play time.",
                accrued - used,
                cfg.claim_blocks_per_hour
            ),
        );
        if !cfg.pvault_enabled {
            return Ok(());
        }
        if let Some(currency) = pvault_ipc::currency().await {
            let mut prices = format!(
                "Buy: {} per block with /buyclaimblocks.",
                currency.format(cfg.claim_block_buy_price)
            );
            if cfg.claim_block_sell_price > 0 {
                prices.push_str(&format!(
                    " Sell: {} per block with /sellclaimblocks.",
                    currency.format(cfg.claim_block_sell_price)
                ));
            }
            messages::info(&player, &prices);
        }
        Ok(())
    }
}

struct Trade {
    action: &'static str,
    player: Player,
    uuid: String,
    account: AccountId,
    blocks: i64,
    total: i64,
    currency: Currency,
}

impl Trade {
    async fn start(
        call: &Call,
        action: &'static str,
        block_price: Option<i64>,
    ) -> Result<Self, String> {
        let player = call.player()?;
        let blocks = i64::from(call.integer("amount")?);
        let block_price = block_price.ok_or_else(|| unavailable(action))?;
        let total = pvault::total_price(blocks, block_price)
            .ok_or("That is too many claim blocks at once.")?;
        let currency = pvault_ipc::currency()
            .await
            .ok_or_else(|| unavailable(action))?;
        let id = player.get_id();
        Ok(Self {
            action,
            uuid: id.to_string(),
            account: pvault_ipc::account_of(&id),
            player,
            blocks,
            total,
            currency,
        })
    }

    fn succeeded(&self, verb: &str, balance: i64) {
        messages::ok(
            &self.player,
            &format!(
                "{verb} {} claim blocks for {}. Balance: {}.",
                self.blocks,
                self.currency.format(self.total),
                self.currency.format(balance)
            ),
        );
    }

    fn describe(&self, failure: Failure) -> String {
        match failure {
            Failure::NotAvailable => unavailable(self.action),
            Failure::Rejected => "The economy plugin rejected the request.".to_string(),
            Failure::VersionMismatch => {
                tracing::error!("PVault speaks a different protocol version");
                "The economy plugin speaks a different protocol version.".to_string()
            }
            Failure::InsufficientFunds { balance } => format!(
                "You need {} but only have {}.",
                self.currency.format(self.total),
                self.currency.format(balance)
            ),
            Failure::Other { message } => {
                format!("{} claim blocks failed: {message}", self.action)
            }
        }
    }
}

fn unavailable(action: &str) -> String {
    format!("{action} claim blocks is not available on this server.")
}

struct Buy;

impl Run for Buy {
    async fn run(&self, call: &Call) -> CommandResult {
        let price = {
            let cfg = &state_read().cfg;
            cfg.pvault_enabled.then_some(cfg.claim_block_buy_price)
        };
        let trade = Trade::start(call, "Buying", price).await?;
        let reason = format!("landclaim: bought {} claim blocks", trade.blocks);
        let reply = pvault_ipc::withdraw(trade.account.clone(), trade.total, reason).await;
        let balance = pvault::classify(reply).map_err(|e| trade.describe(e))?;

        let name = trade.player.get_name();
        {
            let mut guard = state();
            let st: &mut PluginState = &mut guard;
            st.players.touch(&trade.uuid, &name, now_epoch_s(), &st.cfg);
            st.adjust_blocks(&trade.uuid, trade.blocks);
        }
        trade.succeeded("Bought", balance);
        Ok(())
    }
}

struct Sell;

impl Run for Sell {
    async fn run(&self, call: &Call) -> CommandResult {
        let price = {
            let cfg = &state_read().cfg;
            let is_enabled = cfg.pvault_enabled && cfg.claim_block_sell_price > 0;
            is_enabled.then_some(cfg.claim_block_sell_price)
        };
        let trade = Trade::start(call, "Selling", price).await?;
        if !take_unspent_blocks(&trade.uuid, trade.blocks) {
            return Err(format!(
                "You do not have {} unspent claim blocks to sell. See /claimblocks.",
                trade.blocks
            ));
        }

        let reason = format!("landclaim: sold {} claim blocks", trade.blocks);
        let reply = pvault_ipc::deposit(trade.account.clone(), trade.total, reason).await;
        match pvault::classify(reply) {
            Ok(balance) => {
                trade.succeeded("Sold", balance);
                Ok(())
            }
            Err(failure) => {
                state().adjust_blocks(&trade.uuid, trade.blocks);
                Err(trade.describe(failure))
            }
        }
    }
}

fn take_unspent_blocks(uuid: &str, blocks: i64) -> bool {
    let mut st = state();
    let accrued = st.players.accrued_blocks(uuid);
    let used = st.store.used_blocks(uuid);
    pvault::can_sell(blocks, accrued, used) && st.adjust_blocks(uuid, -blocks).is_some()
}
