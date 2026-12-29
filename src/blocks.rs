#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockClass {
    Container,
    Access,
    InteractBuild,
    Plain,
}

pub fn classify(registry_name: &str) -> BlockClass {
    let name = strip_ns(registry_name);
    if is_container(name) {
        BlockClass::Container
    } else if is_interact_build(name) {
        BlockClass::InteractBuild
    } else if is_access(name) {
        BlockClass::Access
    } else {
        BlockClass::Plain
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemUse {
    AltersBlock,
    Places { on_water: bool },
}

pub fn item_use(item: &str, block: &str) -> Option<ItemUse> {
    let (item, block) = (strip_ns(item), strip_ns(block));
    if alters_block(item, block) {
        Some(ItemUse::AltersBlock)
    } else if is_placed_on_water(item) {
        Some(ItemUse::Places { on_water: true })
    } else if is_placed_on_block(item) {
        Some(ItemUse::Places { on_water: false })
    } else {
        None
    }
}

pub fn opens_when_used(block: &str) -> bool {
    matches!(classify(block), BlockClass::Container | BlockClass::Access)
        && !block.ends_with("_pressure_plate")
}

pub fn moves_when_hit(block: &str) -> bool {
    strip_ns(block) == "dragon_egg"
}

pub fn is_claim_tool(item: &str) -> bool {
    strip_ns(item) == "golden_shovel"
}

pub fn is_inspect_tool(item: &str) -> bool {
    strip_ns(item) == "stick"
}

fn strip_ns(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn is_container(name: &str) -> bool {
    matches!(
        name,
        "chest"
            | "barrel"
            | "furnace"
            | "blast_furnace"
            | "smoker"
            | "hopper"
            | "dropper"
            | "dispenser"
            | "brewing_stand"
            | "chiseled_bookshelf"
            | "decorated_pot"
            | "crafter"
            | "vault"
    ) || (name.ends_with("_chest") && name != "ender_chest")
        || name.ends_with("_shelf")
        || name.ends_with("shulker_box")
}

fn is_interact_build(name: &str) -> bool {
    matches!(
        name,
        "lectern"
            | "jukebox"
            | "note_block"
            | "repeater"
            | "comparator"
            | "anvil"
            | "chipped_anvil"
            | "damaged_anvil"
            | "beacon"
            | "flower_pot"
            | "tnt"
            | "campfire"
            | "soul_campfire"
            | "composter"
            | "iron_door"
            | "iron_trapdoor"
            | "cake"
            | "beehive"
            | "bee_nest"
            | "candle"
            | "cave_vines"
            | "cave_vines_plant"
            | "daylight_detector"
            | "dragon_egg"
            | "light"
            | "redstone_wire"
            | "respawn_anchor"
            | "sweet_berry_bush"
    ) || name.starts_with("potted_")
        || name.ends_with("_cake")
        || name.ends_with("_candle")
        || name.ends_with("cauldron")
        || name.ends_with("copper_golem_statue")
}

fn is_access(name: &str) -> bool {
    name.ends_with("_door")
        || name.ends_with("_trapdoor")
        || name.ends_with("_fence_gate")
        || name.ends_with("_button")
        || name.ends_with("_pressure_plate")
        || name == "lever"
        || name == "bell"
        || name.ends_with("_bed")
        || name == "bed"
}

fn is_workstation(name: &str) -> bool {
    matches!(
        name,
        "crafting_table"
            | "ender_chest"
            | "enchanting_table"
            | "grindstone"
            | "loom"
            | "stonecutter"
            | "smithing_table"
            | "cartography_table"
            | "fletching_table"
    )
}

fn alters_block(item: &str, block: &str) -> bool {
    match item {
        "bone_meal" | "honeycomb" | "shears" | "brush" | "debug_stick" => !is_workstation(block),
        "ender_eye" => block == "end_portal_frame",
        "lead" => block.ends_with("_fence"),
        "ink_sac" | "glow_ink_sac" => block.ends_with("_sign"),
        "potion" | "splash_potion" | "lingering_potion" => {
            matches!(block, "dirt" | "coarse_dirt" | "rooted_dirt")
        }
        _ if item.ends_with("_dye") => block.ends_with("_sign"),
        _ => {
            let is_tool = ["_axe", "_hoe", "_shovel"]
                .iter()
                .any(|kind| item.ends_with(kind));
            is_tool && !is_workstation(block)
        }
    }
}

fn is_placed_on_water(item: &str) -> bool {
    matches!(item, "lily_pad" | "frogspawn")
        || item.ends_with("_boat")
        || item.ends_with("_raft")
        || item.ends_with("_spawn_egg")
}

fn is_placed_on_block(item: &str) -> bool {
    matches!(
        item,
        "armor_stand" | "end_crystal" | "item_frame" | "glow_item_frame" | "painting"
    ) || item.ends_with("minecart")
        || item.ends_with("_cushion")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn containers() {
        assert_eq!(classify("minecraft:chest"), BlockClass::Container);
        assert_eq!(classify("minecraft:trapped_chest"), BlockClass::Container);
        assert_eq!(classify("minecraft:barrel"), BlockClass::Container);
        assert_eq!(classify("minecraft:blast_furnace"), BlockClass::Container);
        assert_eq!(classify("minecraft:hopper"), BlockClass::Container);
        assert_eq!(classify("minecraft:brewing_stand"), BlockClass::Container);
        assert_eq!(
            classify("minecraft:chiseled_bookshelf"),
            BlockClass::Container
        );
        assert_eq!(classify("minecraft:decorated_pot"), BlockClass::Container);
        assert_eq!(classify("minecraft:crafter"), BlockClass::Container);
        assert_eq!(classify("minecraft:shulker_box"), BlockClass::Container);
        assert_eq!(
            classify("minecraft:purple_shulker_box"),
            BlockClass::Container
        );
    }

    #[test]
    fn access_blocks() {
        assert_eq!(classify("minecraft:oak_door"), BlockClass::Access);
        assert_eq!(classify("minecraft:oak_trapdoor"), BlockClass::Access);
        assert_eq!(classify("minecraft:spruce_fence_gate"), BlockClass::Access);
        assert_eq!(classify("minecraft:stone_button"), BlockClass::Access);
        assert_eq!(
            classify("minecraft:stone_pressure_plate"),
            BlockClass::Access
        );
        assert_eq!(classify("minecraft:lever"), BlockClass::Access);
        assert_eq!(classify("minecraft:white_bed"), BlockClass::Access);
    }

    #[test]
    fn iron_door_and_trapdoor_are_interact_build() {
        assert_eq!(classify("minecraft:iron_door"), BlockClass::InteractBuild);
        assert_eq!(
            classify("minecraft:iron_trapdoor"),
            BlockClass::InteractBuild
        );
    }

    #[test]
    fn interact_build_blocks() {
        assert_eq!(classify("minecraft:jukebox"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:lectern"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:note_block"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:repeater"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:comparator"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:anvil"), BlockClass::InteractBuild);
        assert_eq!(
            classify("minecraft:chipped_anvil"),
            BlockClass::InteractBuild
        );
        assert_eq!(
            classify("minecraft:damaged_anvil"),
            BlockClass::InteractBuild
        );
        assert_eq!(
            classify("minecraft:soul_campfire"),
            BlockClass::InteractBuild
        );
        assert_eq!(classify("minecraft:beacon"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:flower_pot"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:potted_fern"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:cake"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:candle_cake"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:tnt"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:campfire"), BlockClass::InteractBuild);
        assert_eq!(classify("minecraft:composter"), BlockClass::InteractBuild);
    }

    #[test]
    fn storage_added_since_1_21_is_a_container() {
        for name in [
            "copper_chest",
            "waxed_oxidized_copper_chest",
            "oak_shelf",
            "pale_oak_shelf",
            "vault",
        ] {
            assert_eq!(classify(name), BlockClass::Container, "{name}");
        }
        for name in ["ender_chest", "bookshelf"] {
            assert_eq!(classify(name), BlockClass::Plain, "{name}");
        }
    }

    #[test]
    fn blocks_that_change_when_used_need_build() {
        for name in [
            "beehive",
            "bee_nest",
            "cauldron",
            "water_cauldron",
            "powder_snow_cauldron",
            "respawn_anchor",
            "daylight_detector",
            "dragon_egg",
            "candle",
            "red_candle",
            "sweet_berry_bush",
            "cave_vines_plant",
            "redstone_wire",
            "waxed_copper_golem_statue",
        ] {
            assert_eq!(classify(name), BlockClass::InteractBuild, "{name}");
        }
        assert_eq!(classify("oak_fence_gate"), BlockClass::Access);
        assert!(moves_when_hit("minecraft:dragon_egg"));
        assert!(!moves_when_hit("minecraft:stone"));
    }

    #[test]
    fn opening_a_block_takes_priority_over_the_held_item() {
        for name in ["minecraft:chest", "minecraft:oak_door", "minecraft:lever"] {
            assert!(opens_when_used(name), "{name}");
        }
        for name in ["minecraft:oak_log", "minecraft:oak_pressure_plate"] {
            assert!(!opens_when_used(name), "{name}");
        }
    }

    #[test]
    fn items_that_alter_blocks() {
        let alters = |item, block| item_use(item, block) == Some(ItemUse::AltersBlock);
        assert!(alters("minecraft:iron_axe", "minecraft:oak_log"));
        assert!(alters("minecraft:copper_hoe", "minecraft:grass_block"));
        assert!(alters("minecraft:golden_shovel", "minecraft:grass_block"));
        assert!(alters("minecraft:honeycomb", "minecraft:copper_block"));
        assert!(alters("minecraft:bone_meal", "minecraft:grass_block"));
        assert!(alters("minecraft:shears", "minecraft:pumpkin"));
        assert!(alters("minecraft:red_dye", "minecraft:oak_sign"));
        assert!(alters("minecraft:glow_ink_sac", "minecraft:oak_wall_sign"));
        assert!(alters("minecraft:potion", "minecraft:dirt"));
        assert!(alters("minecraft:lead", "minecraft:oak_fence"));
        assert!(alters("minecraft:ender_eye", "minecraft:end_portal_frame"));
    }

    #[test]
    fn items_that_place_things() {
        for item in ["armor_stand", "tnt_minecart", "item_frame", "red_cushion"] {
            let expected = Some(ItemUse::Places { on_water: false });
            assert_eq!(item_use(item, "stone"), expected, "{item}");
        }
        for item in ["oak_boat", "bamboo_chest_raft", "cow_spawn_egg", "lily_pad"] {
            let expected = Some(ItemUse::Places { on_water: true });
            assert_eq!(item_use(item, "stone"), expected, "{item}");
        }
    }

    #[test]
    fn harmless_item_uses_are_allowed() {
        for (item, block) in [
            ("bread", "stone"),
            ("diamond_pickaxe", "stone"),
            ("diamond_sword", "stone"),
            ("dirt", "stone"),
            ("iron_axe", "crafting_table"),
            ("iron_hoe", "ender_chest"),
            ("potion", "stone"),
            ("red_dye", "stone"),
            ("ender_eye", "stone"),
        ] {
            assert_eq!(item_use(item, block), None, "{item} on {block}");
        }
    }

    #[test]
    fn plain_blocks() {
        assert_eq!(classify("minecraft:stone"), BlockClass::Plain);
        assert_eq!(classify("dirt"), BlockClass::Plain);
        assert_eq!(classify("minecraft:oak_planks"), BlockClass::Plain);
    }

    #[test]
    fn tools() {
        assert!(is_claim_tool("minecraft:golden_shovel"));
        assert!(is_claim_tool("golden_shovel"));
        assert!(!is_claim_tool("minecraft:stick"));
        assert!(is_inspect_tool("minecraft:stick"));
        assert!(!is_inspect_tool("minecraft:golden_shovel"));
    }
}
