use crate::model::ClaimId;

pub const MAX_PUSH: i32 = 12;

enum Facing {
    Horizontal(i32, i32),
    Vertical,
}

fn parse_facing(direction: &str) -> Option<Facing> {
    match direction.trim().to_ascii_lowercase().as_str() {
        "north" => Some(Facing::Horizontal(0, -1)),
        "south" => Some(Facing::Horizontal(0, 1)),
        "west" => Some(Facing::Horizontal(-1, 0)),
        "east" => Some(Facing::Horizontal(1, 0)),
        "up" | "down" => Some(Facing::Vertical),
        _ => None,
    }
}

pub fn crosses_claim_border<F>(px: i32, pz: i32, direction: &str, group_at: F) -> bool
where
    F: Fn(i32, i32) -> Option<ClaimId>,
{
    reaches_other_group(px, pz, direction, MAX_PUSH, group_at)
}

pub fn drags_across_border<F>(
    px: i32,
    pz: i32,
    direction: &str,
    extending: bool,
    blocks: impl IntoIterator<Item = (i32, i32)>,
    group_at: F,
) -> bool
where
    F: Fn(i32, i32) -> Option<ClaimId>,
{
    let own = group_at(px, pz);
    let (dx, dz) = match parse_facing(direction) {
        Some(Facing::Horizontal(dx, dz)) if extending => (dx, dz),
        Some(Facing::Horizontal(dx, dz)) => (-dx, -dz),
        Some(Facing::Vertical) | None => (0, 0),
    };
    blocks
        .into_iter()
        .any(|(x, z)| group_at(x, z) != own || group_at(x + dx, z + dz) != own)
}

pub fn dispenses_across_border<F>(px: i32, pz: i32, direction: &str, group_at: F) -> bool
where
    F: Fn(i32, i32) -> Option<ClaimId>,
{
    reaches_other_group(px, pz, direction, 1, group_at)
}

fn reaches_other_group<F>(px: i32, pz: i32, direction: &str, reach: i32, group_at: F) -> bool
where
    F: Fn(i32, i32) -> Option<ClaimId>,
{
    let own = group_at(px, pz);
    match parse_facing(direction) {
        Some(Facing::Vertical) => false,
        Some(Facing::Horizontal(dx, dz)) => {
            (1..=reach).any(|i| group_at(px + dx * i, pz + dz * i) != own)
        }
        None => {
            own.is_some()
                && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .any(|(dx, dz)| group_at(px + dx, pz + dz) != own)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(lo: i32, hi: i32) -> impl Fn(i32, i32) -> Option<ClaimId> {
        move |x, _z| if x >= lo && x < hi { Some(1) } else { None }
    }

    #[test]
    fn wilderness_piston_reaching_into_a_claim_is_cancelled() {
        assert!(crosses_claim_border(-1, 0, "East", band(0, 10)));
        assert!(!crosses_claim_border(-1, 0, "West", band(0, 10)));
    }

    #[test]
    fn claim_piston_reaching_into_wilderness_is_cancelled() {
        assert!(crosses_claim_border(9, 0, "East", band(0, 10)));
        assert!(!crosses_claim_border(15, 0, "West", band(0, 30)));
    }

    #[test]
    fn fully_inside_one_claim_is_allowed() {
        let wide = band(0, 1000);
        for dir in ["North", "South", "East", "West"] {
            assert!(!crosses_claim_border(500, 500, dir, &wide), "{dir}");
        }
    }

    #[test]
    fn fully_in_wilderness_is_allowed() {
        let none = |_: i32, _: i32| None;
        for dir in ["North", "South", "East", "West", "Up", "Down"] {
            assert!(!crosses_claim_border(0, 0, dir, none), "{dir}");
        }
    }

    #[test]
    fn between_two_different_claims_is_cancelled() {
        let two = |x: i32, _z: i32| match x {
            0..=4 => Some(1u64),
            7..=11 => Some(2u64),
            _ => None,
        };
        assert!(crosses_claim_border(4, 0, "East", two));
    }

    #[test]
    fn vertical_pistons_never_cross_column_claims() {
        assert!(!crosses_claim_border(9, 0, "Up", band(0, 10)));
        assert!(!crosses_claim_border(-1, 0, "Down", band(0, 10)));
    }

    #[test]
    fn direction_parsing_is_case_insensitive() {
        assert!(crosses_claim_border(9, 0, "east", band(0, 10)));
        assert!(crosses_claim_border(9, 0, "EAST", band(0, 10)));
        assert_eq!(
            crosses_claim_border(9, 0, "north", band(0, 10)),
            crosses_claim_border(9, 0, "North", band(0, 10)),
        );
    }

    #[test]
    fn north_south_move_along_z_axis() {
        let zband = |_x: i32, z: i32| if (0..10).contains(&z) { Some(1) } else { None };
        assert!(crosses_claim_border(0, 10, "North", zband));
        assert!(!crosses_claim_border(0, 10, "South", zband));
    }

    #[test]
    fn max_push_boundary_is_inclusive() {
        let at = band(MAX_PUSH, MAX_PUSH + 1);
        assert!(crosses_claim_border(0, 0, "East", &at));
        let far = band(MAX_PUSH + 1, MAX_PUSH + 2);
        assert!(!crosses_claim_border(0, 0, "East", &far));
    }

    #[test]
    fn dragged_blocks_may_not_cross_a_border() {
        for dir in ["South", "Up"] {
            assert!(!crosses_claim_border(-1, 0, dir, band(0, 10)), "{dir}");
            assert!(
                drags_across_border(-1, 0, dir, true, [(-1, 1), (0, 1)], band(0, 10)),
                "{dir}"
            );
            assert!(
                !drags_across_border(-1, 0, dir, true, [(-1, 1), (-2, 1)], band(0, 10)),
                "{dir}"
            );
        }
        assert!(drags_across_border(
            5,
            0,
            "East",
            true,
            [(9, 1)],
            band(0, 10)
        ));
        assert!(!drags_across_border(
            5,
            0,
            "East",
            false,
            [(9, 1)],
            band(0, 10)
        ));
        assert!(drags_across_border(
            5,
            0,
            "East",
            false,
            [(0, 1)],
            band(0, 10)
        ));
        assert!(!drags_across_border(-1, 0, "South", true, [], band(0, 10)));
    }

    #[test]
    fn dispenser_only_reaches_the_block_in_front() {
        assert!(dispenses_across_border(-1, 0, "east", band(0, 10)));
        assert!(dispenses_across_border(0, 0, "west", band(0, 10)));
        assert!(!dispenses_across_border(-2, 0, "east", band(0, 10)));
        assert!(!dispenses_across_border(-1, 0, "north", band(0, 10)));
        assert!(!dispenses_across_border(0, 0, "down", band(0, 10)));
    }

    #[test]
    fn unparseable_direction_fails_closed_only_inside_a_claim() {
        assert!(!crosses_claim_border(-1, 0, "sideways", band(0, 10)));
        assert!(crosses_claim_border(9, 0, "sideways", band(0, 10)));
        assert!(!crosses_claim_border(500, 500, "sideways", band(0, 1000)));
    }
}
