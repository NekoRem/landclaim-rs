use crate::model::Claim;

pub const STEP: i32 = 5;
pub const CORNER_ARM: i32 = 2;

pub fn border_points(claim: &Claim) -> Vec<(i32, i32, bool)> {
    let mut points: Vec<(i32, i32, bool)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push = |points: &mut Vec<(i32, i32, bool)>, x: i32, z: i32, corner: bool| {
        if seen.insert((x, z)) {
            points.push((x, z, corner));
        }
    };

    for (cx, cz) in [
        (claim.min_x, claim.min_z),
        (claim.max_x, claim.min_z),
        (claim.min_x, claim.max_z),
        (claim.max_x, claim.max_z),
    ] {
        push(&mut points, cx, cz, true);
        let dx = if cx == claim.min_x { 1 } else { -1 };
        let dz = if cz == claim.min_z { 1 } else { -1 };
        for i in 1..=CORNER_ARM {
            let ax = cx + dx * i;
            if ax >= claim.min_x && ax <= claim.max_x {
                push(&mut points, ax, cz, true);
            }
            let az = cz + dz * i;
            if az >= claim.min_z && az <= claim.max_z {
                push(&mut points, cx, az, true);
            }
        }
    }

    let mut x = claim.min_x + STEP;
    while x < claim.max_x {
        push(&mut points, x, claim.min_z, false);
        push(&mut points, x, claim.max_z, false);
        x += STEP;
    }
    let mut z = claim.min_z + STEP;
    while z < claim.max_z {
        push(&mut points, claim.min_x, z, false);
        push(&mut points, claim.max_x, z, false);
        z += STEP;
    }

    points
}
#[cfg(test)]
mod tests {
    use super::*;

    fn claim(min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> Claim {
        Claim {
            id: 1,
            world: "w".into(),
            min_x,
            min_z,
            max_x,
            max_z,
            owner: "u".into(),
            owner_name: "O".into(),
            trusts: Default::default(),
            created_at_epoch_s: 0,
            parent_id: None,
            inherit_nothing: false,
            explosions_allowed: false,
        }
    }

    #[test]
    fn border_points_are_unique_columns() {
        for c in [claim(0, 0, 9, 9), claim(0, 0, 4, 24), claim(-7, -7, 40, 3)] {
            let pts = border_points(&c);
            let mut seen = std::collections::HashSet::new();
            for (x, z, _) in &pts {
                assert!(seen.insert((*x, *z)), "duplicate column ({x},{z})");
            }
        }
    }

    #[test]
    fn corners_get_l_shaped_accents_inside_bounds() {
        let c = claim(0, 0, 19, 19);
        let pts = border_points(&c);
        let corner_at = |x: i32, z: i32| pts.iter().any(|&(px, pz, k)| (px, pz) == (x, z) && k);
        assert!(corner_at(0, 0) && corner_at(1, 0) && corner_at(2, 0));
        assert!(corner_at(0, 1) && corner_at(0, 2));
        assert!(corner_at(19, 19) && corner_at(18, 19) && corner_at(19, 18));
        assert!(pts.iter().all(|&(x, z, _)| c.contains("w", x, z)));
    }

    #[test]
    fn every_point_lies_on_an_edge() {
        let c = claim(-5, -5, 30, 12);
        for (x, z, _) in border_points(&c) {
            assert!(
                x == c.min_x || x == c.max_x || z == c.min_z || z == c.max_z,
                "({x},{z}) is not on the border"
            );
        }
    }
}
