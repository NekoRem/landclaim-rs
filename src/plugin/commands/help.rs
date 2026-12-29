use pumpkin_plugin_api::Context;
use pumpkin_plugin_api::common::NamedColor;

use crate::help::{Category, ENTRIES, Entry, suggest_command};
use crate::perms;

use super::super::messages::colored;
use super::{Call, CommandResult, Run, register_simple};

pub async fn register(ctx: &Context) {
    register_simple(
        ctx,
        "landclaim",
        "List every LandClaim command you can use",
        perms::HELP,
        Help,
    )
    .await;
}

struct Help;

impl Run for Help {
    async fn run(&self, call: &Call) -> CommandResult {
        let title = concat!("LandClaim v", env!("CARGO_PKG_VERSION"));
        let mut message = colored(title, NamedColor::Gold);
        for category in Category::ORDER {
            let entries = visible_entries(call, category).await;
            if entries.is_empty() {
                continue;
            }
            let header = format!("\n{}", category.title());
            message = message.add_child(colored(&header, NamedColor::Yellow).bold(true));
            for entry in entries {
                let usage = colored(&format!("\n  {}", entry.usage), NamedColor::Aqua)
                    .click_suggest_command(&suggest_command(entry.usage));
                let description = colored(&format!(" - {}", entry.description), NamedColor::Gray);
                message = message.add_child(usage).add_child(description);
            }
        }
        call.sender.send_system_message(message);
        Ok(())
    }
}

async fn visible_entries(call: &Call, category: Category) -> Vec<&'static Entry> {
    let mut visible = Vec::new();
    for entry in ENTRIES.iter().filter(|e| e.category == category) {
        if call
            .sender
            .has_permission(entry.permission.to_string())
            .await
        {
            visible.push(entry);
        }
    }
    visible
}
