use crate::perms;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Claiming,
    Trust,
    Subdivisions,
    ClaimBlocks,
    Admin,
}

impl Category {
    pub const ORDER: [Category; 5] = [
        Category::Claiming,
        Category::Trust,
        Category::Subdivisions,
        Category::ClaimBlocks,
        Category::Admin,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Category::Claiming => "Claiming",
            Category::Trust => "Trust",
            Category::Subdivisions => "Subdivisions",
            Category::ClaimBlocks => "Claim blocks",
            Category::Admin => "Admin",
        }
    }
}

pub struct Entry {
    pub usage: &'static str,
    pub description: &'static str,
    pub permission: &'static str,
    pub category: Category,
}

pub const ENTRIES: &[Entry] = &[
    Entry {
        usage: "/claim",
        description: "Create or view your land claims",
        permission: perms::CLAIM,
        category: Category::Claiming,
    },
    Entry {
        usage: "/claim radius <n>",
        description: "Claim a square of the given radius around you",
        permission: perms::CLAIM,
        category: Category::Claiming,
    },
    Entry {
        usage: "/abandonclaim",
        description: "Abandon the claim you are standing in",
        permission: perms::ABANDON,
        category: Category::Claiming,
    },
    Entry {
        usage: "/abandonallclaims",
        description: "Abandon ALL of your claims",
        permission: perms::ABANDON,
        category: Category::Claiming,
    },
    Entry {
        usage: "/claimlist",
        description: "List your claims",
        permission: perms::CLAIMLIST,
        category: Category::Claiming,
    },
    Entry {
        usage: "/transferclaim <player>",
        description: "Transfer the claim you are standing in to another player",
        permission: perms::TRANSFER,
        category: Category::Claiming,
    },
    Entry {
        usage: "/claimexplosions",
        description: "Toggle whether explosions may damage the claim you stand in",
        permission: perms::CLAIMEXPLOSIONS,
        category: Category::Claiming,
    },
    Entry {
        usage: "/trapped",
        description: "Teleport out of a claim you are stuck in",
        permission: perms::TRAPPED,
        category: Category::Claiming,
    },
    Entry {
        usage: "/trust <player> [access|container|build|manage]",
        description: "Trust a player in the claim you are standing in",
        permission: perms::TRUST,
        category: Category::Trust,
    },
    Entry {
        usage: "/untrust <player>",
        description: "Remove a player's trust in the claim you are standing in",
        permission: perms::UNTRUST,
        category: Category::Trust,
    },
    Entry {
        usage: "/trustlist",
        description: "Show trust entries for the claim you are standing in",
        permission: perms::TRUSTLIST,
        category: Category::Trust,
    },
    Entry {
        usage: "/subdivideclaims",
        description: "Switch the golden shovel to subdivision mode",
        permission: perms::SUBDIVIDE,
        category: Category::Subdivisions,
    },
    Entry {
        usage: "/basicclaims",
        description: "Switch the golden shovel back to normal claiming",
        permission: perms::SUBDIVIDE,
        category: Category::Subdivisions,
    },
    Entry {
        usage: "/restrictsubclaim",
        description: "Toggle whether the subdivision you stand in inherits parent trust",
        permission: perms::SUBDIVIDE,
        category: Category::Subdivisions,
    },
    Entry {
        usage: "/claimblocks",
        description: "Show your claim-block balance",
        permission: perms::CLAIMLIST,
        category: Category::ClaimBlocks,
    },
    Entry {
        usage: "/buyclaimblocks <amount>",
        description: "Buy claim blocks with server currency",
        permission: perms::BUY,
        category: Category::ClaimBlocks,
    },
    Entry {
        usage: "/sellclaimblocks <amount>",
        description: "Sell claim blocks for server currency",
        permission: perms::SELL,
        category: Category::ClaimBlocks,
    },
    Entry {
        usage: "/claimadmin ignore",
        description: "Toggle bypassing protection on all claims",
        permission: perms::ADMIN,
        category: Category::Admin,
    },
    Entry {
        usage: "/claimadmin info",
        description: "Show details of the claim you are standing in",
        permission: perms::ADMIN,
        category: Category::Admin,
    },
    Entry {
        usage: "/claimadmin delete",
        description: "Delete the claim you are standing in",
        permission: perms::ADMIN,
        category: Category::Admin,
    },
    Entry {
        usage: "/claimadmin deleteall <player>",
        description: "Delete all of a player's claims",
        permission: perms::ADMIN,
        category: Category::Admin,
    },
    Entry {
        usage: "/claimadmin addblocks <player> <amount>",
        description: "Grant (or remove) claim blocks for a player",
        permission: perms::ADMIN,
        category: Category::Admin,
    },
];

#[must_use]
pub fn suggest_command(usage: &str) -> String {
    let end = usage.find(['<', '[']).unwrap_or(usage.len());
    usage[..end].trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_duplicate_usages() {
        let mut seen = HashSet::new();
        for e in ENTRIES {
            assert!(seen.insert(e.usage), "duplicate usage {}", e.usage);
        }
    }

    #[test]
    fn every_permission_is_known() {
        for e in ENTRIES {
            assert!(
                perms::ALL.iter().any(|(node, _)| *node == e.permission),
                "{} references unknown permission {}",
                e.usage,
                e.permission
            );
        }
    }

    #[test]
    fn every_category_is_non_empty() {
        for cat in Category::ORDER {
            assert!(
                ENTRIES.iter().any(|e| e.category == cat),
                "category {} has no entries",
                cat.title()
            );
        }
    }

    #[test]
    fn suggest_strips_argument_placeholders() {
        assert_eq!(suggest_command("/claim"), "/claim");
        assert_eq!(suggest_command("/claim radius <n>"), "/claim radius");
        assert_eq!(
            suggest_command("/trust <player> [access|container|build|manage]"),
            "/trust"
        );
        assert_eq!(
            suggest_command("/claimadmin addblocks <player> <amount>"),
            "/claimadmin addblocks"
        );
    }
}
