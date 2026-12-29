pub const CLAIM: &str = "landclaim:claim";
pub const ABANDON: &str = "landclaim:abandonclaim";
pub const CLAIMLIST: &str = "landclaim:claimlist";
pub const TRUST: &str = "landclaim:trust";
pub const UNTRUST: &str = "landclaim:untrust";
pub const TRUSTLIST: &str = "landclaim:trustlist";
pub const TRAPPED: &str = "landclaim:trapped";
pub const TRANSFER: &str = "landclaim:transferclaim";
pub const SUBDIVIDE: &str = "landclaim:subdivide";
pub const CLAIMEXPLOSIONS: &str = "landclaim:claimexplosions";
pub const BUY: &str = "landclaim:buyclaimblocks";
pub const SELL: &str = "landclaim:sellclaimblocks";
pub const HELP: &str = "landclaim:help";
pub const ADMIN: &str = "landclaim:admin";

pub const ALL: &[(&str, &str)] = &[
    (CLAIM, "Create and view land claims"),
    (ABANDON, "Abandon your own claims"),
    (CLAIMLIST, "List your claims"),
    (TRUST, "Grant trust in your claims"),
    (UNTRUST, "Revoke trust in your claims"),
    (TRUSTLIST, "View trust in your claims"),
    (TRAPPED, "Teleport out of a claim you are stuck in"),
    (TRANSFER, "Transfer your claims to other players"),
    (SUBDIVIDE, "Create and manage subdivisions of your claims"),
    (CLAIMEXPLOSIONS, "Toggle explosions in your claims"),
    (BUY, "Buy claim blocks with server currency"),
    (SELL, "Sell claim blocks for server currency"),
    (HELP, "See the /landclaim command list"),
    (ADMIN, "Bypass and manage any land claim"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_nodes_are_namespaced_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (node, _) in ALL {
            assert!(
                node.starts_with("landclaim:"),
                "{node} is not in the landclaim namespace"
            );
            assert!(seen.insert(*node), "duplicate permission node {node}");
        }
    }
}
