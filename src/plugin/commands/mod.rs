mod admin;
mod claims;
mod economy;
mod help;
mod subdivisions;
mod trapped;
mod trust;

use pumpkin_plugin_api::command::{
    Arg, ArgumentType, Command, CommandError, CommandNode, CommandSender, ConsumedArgs, StringType,
};
use pumpkin_plugin_api::command_wit::Number;
use pumpkin_plugin_api::commands::CommandHandler;
use pumpkin_plugin_api::common::NamedColor;
use pumpkin_plugin_api::permission::{Permission, PermissionDefault, PermissionLevel};
use pumpkin_plugin_api::player::Player;
use pumpkin_plugin_api::{Context, Server};

use crate::model::Claim;
use crate::perms;

use super::messages::colored;
use super::state::PluginState;

pub async fn register_all(ctx: &Context) -> Result<(), String> {
    register_permissions(ctx)?;
    help::register(ctx).await;
    claims::register(ctx).await;
    trapped::register(ctx).await;
    trust::register(ctx).await;
    subdivisions::register(ctx).await;
    economy::register(ctx).await;
    admin::register(ctx).await;
    Ok(())
}

fn register_permissions(ctx: &Context) -> Result<(), String> {
    for (node, description) in perms::ALL {
        let default = if *node == perms::ADMIN {
            PermissionDefault::Op(PermissionLevel::Two)
        } else {
            PermissionDefault::Allow
        };
        ctx.register_permission(&Permission {
            node: (*node).to_string(),
            description: (*description).to_string(),
            default,
            children: Vec::new(),
        })?;
    }
    Ok(())
}

type CommandResult = Result<(), String>;

trait Run: Send + Sync + 'static {
    async fn run(&self, call: &Call) -> CommandResult;
}

struct Handler<R>(R);

impl<R: Run> CommandHandler for Handler<R> {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let call = Call {
            sender,
            server,
            args,
        };
        if let Err(message) = self.0.run(&call).await {
            call.sender
                .send_system_message(colored(&message, NamedColor::Red));
        }
        Ok(0)
    }
}

struct Usage(&'static str);

impl Run for Usage {
    async fn run(&self, call: &Call) -> CommandResult {
        call.reply(&format!("Usage: {}", self.0));
        Ok(())
    }
}

struct Call {
    sender: CommandSender,
    server: Server,
    args: ConsumedArgs,
}

impl Call {
    fn reply(&self, text: &str) {
        self.sender
            .send_system_message(colored(text, NamedColor::Gray));
    }

    fn player(&self) -> Result<Player, String> {
        self.sender
            .as_player()
            .ok_or_else(|| "Players only.".to_string())
    }

    fn standing(&self) -> Result<Standing, String> {
        let player = self.player()?;
        let (x, _, z) = player.get_position();
        Ok(Standing {
            uuid: player.get_id().to_string(),
            world: player.get_world().get_dimension(),
            x: x.floor() as i32,
            z: z.floor() as i32,
            player,
        })
    }

    fn word(&self, name: &str) -> Result<String, String> {
        match self.args.get_value(name) {
            Arg::Simple(word) => Ok(word),
            _ => Err(format!("Missing argument: {name}")),
        }
    }

    fn integer(&self, name: &str) -> Result<i32, String> {
        match self.args.get_value(name) {
            Arg::Num(Ok(Number::Int32(value))) => Ok(value),
            _ => Err(format!("Invalid number: {name}")),
        }
    }

    fn online_player(&self, name: &str) -> Result<Player, String> {
        self.server
            .get_player_by_name(name)
            .ok_or_else(|| "That player must be online.".to_string())
    }
}

struct Standing {
    player: Player,
    uuid: String,
    world: String,
    x: i32,
    z: i32,
}

impl Standing {
    fn claim<'a>(&self, st: &'a PluginState) -> Result<&'a Claim, String> {
        st.store
            .claim_at(&self.world, self.x, self.z)
            .ok_or_else(|| "You are not standing in a claim.".to_string())
    }

    fn owned_claim<'a>(&self, st: &'a PluginState) -> Result<&'a Claim, String> {
        let claim = self.claim(st)?;
        if claim.is_owner(&self.uuid) || st.is_admin(&self.uuid) {
            Ok(claim)
        } else {
            Err("You do not own this claim.".to_string())
        }
    }
}

fn command(name: &str, description: &str) -> Command {
    Command::new(&[name.to_string()], description)
}

async fn register_simple(
    ctx: &Context,
    name: &str,
    description: &str,
    permission: &str,
    handler: impl Run,
) {
    let command = command(name, description).execute(Handler(handler));
    ctx.register_command(command, permission.to_string()).await;
}

async fn register_with_argument(
    ctx: &Context,
    name: &str,
    description: &str,
    permission: &str,
    usage: &'static str,
    argument: CommandNode,
) {
    let command = command(name, description)
        .then(argument)
        .execute(Handler(Usage(usage)));
    ctx.register_command(command, permission.to_string()).await;
}

fn word_argument(name: &str) -> CommandNode {
    CommandNode::argument(name, &ArgumentType::String(StringType::SingleWord))
}

fn integer_argument(name: &str, min: i32, max: i32) -> CommandNode {
    CommandNode::argument(name, &ArgumentType::Integer((Some(min), Some(max))))
}
