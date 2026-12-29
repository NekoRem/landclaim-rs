use std::collections::HashMap;

use crate::model::{Claim, ClaimError, ClaimId, ClaimStore, Rect};

pub const PENDING_EXPIRY_S: u64 = 300;
pub const RADIUS_MIN: i32 = 3;
pub const RADIUS_MAX: i32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShovelMode {
    #[default]
    Basic,
    Subdivide,
}

#[derive(Debug, Clone, Copy)]
pub struct Click<'a> {
    pub uuid: &'a str,
    pub name: &'a str,
    pub world: &'a str,
    pub x: i32,
    pub z: i32,
    pub now: u64,
    pub admin: bool,
    pub can_claim: bool,
    pub can_subdivide: bool,
    pub budget: Option<i64>,
    pub mode: ShovelMode,
}

impl Click<'_> {
    fn can_edit(&self, claim: &Claim) -> bool {
        claim.is_owner(self.uuid) || self.admin
    }

    fn may_do(&self, action: PendingAction, store: &ClaimStore) -> bool {
        let edits_plot = match action {
            PendingAction::NewClaim => false,
            PendingAction::NewChild(_) => true,
            PendingAction::Resize(id) => store.claims.get(&id).is_some_and(Claim::is_subdivision),
        };
        if edits_plot {
            self.can_subdivide
        } else {
            self.can_claim
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingAction {
    NewClaim,
    NewChild(ClaimId),
    Resize(ClaimId),
}

#[derive(Debug, Clone)]
pub struct Selection {
    pub action: PendingAction,
    pub world: String,
    pub x: i32,
    pub z: i32,
    at_epoch_s: u64,
}

impl Selection {
    fn claim<'a>(&self, store: &'a ClaimStore) -> Option<&'a Claim> {
        match self.action {
            PendingAction::NewClaim => None,
            PendingAction::NewChild(id) | PendingAction::Resize(id) => store.claims.get(&id),
        }
    }

    fn is_expired(&self, now: u64) -> bool {
        now.saturating_sub(self.at_epoch_s) >= PENDING_EXPIRY_S
    }
}

#[derive(Default)]
pub struct PendingCorners(HashMap<String, Selection>);

#[derive(Debug, PartialEq, Eq)]
pub enum ShovelOutcome {
    FirstCorner,
    Created(ClaimId),
    CreatedChild(ClaimId),
    ResizeStarted(ClaimId),
    Resized(ClaimId),
    NotYourClaim,
    NoPermission,
    InsideClaim { owner_name: String },
    Failed(ClaimError),
    CrossWorld,
}

impl PendingCorners {
    pub fn click(&mut self, store: &mut ClaimStore, click: Click<'_>) -> ShovelOutcome {
        if self.is_forbidden(store, click) {
            self.clear(click.uuid);
            return ShovelOutcome::NoPermission;
        }
        let outcome = self.advance(store, click);
        if self.is_forbidden(store, click) {
            self.clear(click.uuid);
            return ShovelOutcome::NoPermission;
        }
        outcome
    }

    fn is_forbidden(&self, store: &ClaimStore, click: Click<'_>) -> bool {
        self.get(click.uuid, click.now)
            .is_some_and(|selection| !click.may_do(selection.action, store))
    }

    fn advance(&mut self, store: &mut ClaimStore, click: Click<'_>) -> ShovelOutcome {
        let Some(selection) = self.get(click.uuid, click.now).cloned() else {
            return self.first_click(store, click);
        };
        if selection.world != click.world {
            self.clear(click.uuid);
            return match self.first_click(store, click) {
                ShovelOutcome::FirstCorner => ShovelOutcome::CrossWorld,
                other => other,
            };
        }
        let lost_access = selection
            .claim(store)
            .is_some_and(|claim| !click.can_edit(claim));
        if lost_access {
            self.clear(click.uuid);
            return self.first_click(store, click);
        }
        match finish_selection(store, &selection, click) {
            Ok(outcome) => {
                self.clear(click.uuid);
                outcome
            }
            Err(ClaimError::NotFound) if matches!(selection.action, PendingAction::Resize(_)) => {
                self.clear(click.uuid);
                self.first_click(store, click)
            }
            Err(e) => ShovelOutcome::Failed(e),
        }
    }

    fn first_click(&mut self, store: &ClaimStore, click: Click<'_>) -> ShovelOutcome {
        let clicked = (click.x, click.z);
        let Some(claim) = store.claim_at(click.world, click.x, click.z) else {
            return match click.mode {
                ShovelMode::Basic => {
                    self.select(click, clicked, PendingAction::NewClaim);
                    ShovelOutcome::FirstCorner
                }
                ShovelMode::Subdivide => ShovelOutcome::NotYourClaim,
            };
        };

        let can_edit = click.can_edit(claim);
        if can_edit && let Some(anchor) = claim.opposite_corner(click.x, click.z) {
            self.select(click, anchor, PendingAction::Resize(claim.id));
            return ShovelOutcome::ResizeStarted(claim.id);
        }
        match click.mode {
            ShovelMode::Subdivide if !can_edit => ShovelOutcome::NotYourClaim,
            ShovelMode::Subdivide if !claim.is_subdivision() => {
                self.select(click, clicked, PendingAction::NewChild(claim.id));
                ShovelOutcome::FirstCorner
            }
            _ => ShovelOutcome::InsideClaim {
                owner_name: claim.owner_name.clone(),
            },
        }
    }

    fn select(&mut self, click: Click<'_>, (x, z): (i32, i32), action: PendingAction) {
        self.0.insert(
            click.uuid.to_string(),
            Selection {
                action,
                world: click.world.to_string(),
                x,
                z,
                at_epoch_s: click.now,
            },
        );
    }

    pub fn get(&self, uuid: &str, now: u64) -> Option<&Selection> {
        self.0.get(uuid).filter(|s| !s.is_expired(now))
    }

    pub fn clear(&mut self, uuid: &str) {
        self.0.remove(uuid);
    }

    pub fn prune_expired(&mut self, now: u64) {
        self.0.retain(|_, s| !s.is_expired(now));
    }
}

fn finish_selection(
    store: &mut ClaimStore,
    selection: &Selection,
    click: Click<'_>,
) -> Result<ShovelOutcome, ClaimError> {
    let rect = Rect::from_corners(selection.x, selection.z, click.x, click.z);
    match selection.action {
        PendingAction::NewClaim => store
            .try_create(
                click.world.to_string(),
                click.uuid.to_string(),
                click.name.to_string(),
                rect,
                click.now,
                click.budget,
            )
            .map(ShovelOutcome::Created),
        PendingAction::NewChild(parent_id) => store
            .try_create_child(parent_id, rect, click.now)
            .map(ShovelOutcome::CreatedChild),
        PendingAction::Resize(id) => store
            .try_resize(id, rect, click.budget)
            .map(|()| ShovelOutcome::Resized(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ClaimError, ClaimStore};

    #[allow(clippy::too_many_arguments)]
    fn click(
        pending: &mut PendingCorners,
        store: &mut ClaimStore,
        uuid: &str,
        name: &str,
        world: &str,
        x: i32,
        z: i32,
        now: u64,
        admin: bool,
        budget: Option<i64>,
    ) -> ShovelOutcome {
        pending.click(
            store,
            Click {
                uuid,
                name,
                world,
                x,
                z,
                now,
                admin,
                can_claim: true,
                can_subdivide: true,
                budget,
                mode: ShovelMode::Basic,
            },
        )
    }

    #[test]
    fn get_respects_expiry() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "A",
            "w",
            0,
            0,
            1000,
            false,
            None,
        );
        assert!(pending.get("u1", 1000 + PENDING_EXPIRY_S - 1).is_some());
        assert!(pending.get("u1", 1000 + PENDING_EXPIRY_S).is_none());
        assert!(pending.get("u2", 1000).is_none());
    }

    #[test]
    fn first_click_sets_corner() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            0,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::FirstCorner));
    }

    #[test]
    fn second_click_creates_normalized_rect() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            9,
            9,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            1,
            false,
            None,
        );
        let id = match out {
            ShovelOutcome::Created(id) => id,
            other => panic!("expected Created, got {other:?}"),
        };
        let c = store.claims.get(&id).unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 9, 9));
        assert!(matches!(
            click(
                &mut pending,
                &mut store,
                "u1",
                "Alice",
                "w",
                100,
                100,
                2,
                false,
                None
            ),
            ShovelOutcome::FirstCorner
        ));
    }

    #[test]
    fn expired_pending_is_fresh_first_corner() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            9,
            9,
            PENDING_EXPIRY_S,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::FirstCorner));
        assert!(store.claims.is_empty());
    }

    #[test]
    fn cross_world_restarts_then_completes() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w1",
            0,
            0,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w2",
            0,
            0,
            1,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::CrossWorld));
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w2",
            9,
            9,
            2,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Created(_)));
        assert_eq!(store.claims.len(), 1);
        assert_eq!(
            store.claim_at("w2", 5, 5).map(|c| c.world.clone()),
            Some("w2".into())
        );
    }

    #[test]
    fn failed_too_small_keeps_corner_a() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            2,
            2,
            1,
            false,
            None,
        );
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::TooSmall { .. })
        ));
        assert!(store.claims.is_empty());
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            9,
            9,
            2,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Created(_)));
        let c = store.claims.values().next().unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 9, 9));
    }

    #[test]
    fn failed_overlaps_keeps_corner_a() {
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 40, 40),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            100,
            100,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            20,
            20,
            1,
            false,
            None,
        );
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::Overlaps { .. })
        ));
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            60,
            60,
            2,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Created(_)));
    }

    #[test]
    fn clear_removes_pending() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            0,
            false,
            None,
        );
        pending.clear("u1");
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            9,
            9,
            1,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::FirstCorner));
    }

    #[test]
    fn prune_expired_keeps_fresh_and_drops_stale() {
        let mut store = ClaimStore::default();
        let mut pending = PendingCorners::default();

        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            0,
            0,
            0,
            false,
            None,
        );
        pending.prune_expired(10);
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            9,
            9,
            11,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Created(_)));

        click(
            &mut pending,
            &mut store,
            "u2",
            "Bob",
            "w",
            100,
            100,
            0,
            false,
            None,
        );
        pending.prune_expired(PENDING_EXPIRY_S);
        let out = click(
            &mut pending,
            &mut store,
            "u2",
            "Bob",
            "w",
            109,
            109,
            PENDING_EXPIRY_S,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::FirstCorner));
    }

    #[test]
    fn first_click_inside_claim_is_rejected_without_pending() {
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            5,
            5,
            0,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::InsideClaim { .. }));
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            100,
            100,
            1,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::FirstCorner));
    }

    #[test]
    fn owner_corner_click_starts_resize_and_second_click_resizes() {
        let mut store = ClaimStore::default();
        let id = store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            9,
            9,
            0,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::ResizeStarted(i) if i == id));
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            19,
            19,
            1,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Resized(i) if i == id));
        let c = store.claims.get(&id).unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 19, 19));
        assert!(store.claim_at("w", 15, 15).is_some());
    }

    #[test]
    fn non_owner_corner_click_denied_but_admin_allowed() {
        let mut store = ClaimStore::default();
        let id = store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        let out = click(
            &mut pending,
            &mut store,
            "intruder",
            "I",
            "w",
            9,
            9,
            0,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::InsideClaim { .. }));
        let out = click(
            &mut pending,
            &mut store,
            "admin",
            "A",
            "w",
            9,
            9,
            0,
            true,
            None,
        );
        assert!(matches!(out, ShovelOutcome::ResizeStarted(i) if i == id));
    }

    #[test]
    fn failed_resize_keeps_pending_for_retry() {
        let mut store = ClaimStore::default();
        let id = store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            9,
            9,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            3,
            3,
            1,
            false,
            None,
        );
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::TooSmall { .. })
        ));
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            14,
            14,
            2,
            false,
            None,
        );
        assert!(matches!(out, ShovelOutcome::Resized(i) if i == id));
        let c = store.claims.get(&id).unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 14, 14));
    }

    #[test]
    fn resize_cannot_overlap_other_claim() {
        let mut store = ClaimStore::default();
        let id = store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        store
            .try_create(
                "w".into(),
                "other".into(),
                "B".into(),
                Rect::from_corners(20, 0, 29, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            9,
            9,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "owner",
            "O",
            "w",
            25,
            9,
            1,
            false,
            None,
        );
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::Overlaps { .. })
        ));
        let c = store.claims.get(&id).unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 9, 9));
    }

    #[test]
    fn second_corner_of_new_claim_inside_existing_claim_still_overlap_fails() {
        let mut store = ClaimStore::default();
        store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            20,
            20,
            0,
            false,
            None,
        );
        let out = click(
            &mut pending,
            &mut store,
            "u1",
            "Alice",
            "w",
            5,
            5,
            1,
            false,
            None,
        );
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::Overlaps { .. })
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn sub_click(
        pending: &mut PendingCorners,
        store: &mut ClaimStore,
        uuid: &str,
        world: &str,
        x: i32,
        z: i32,
        now: u64,
        admin: bool,
    ) -> ShovelOutcome {
        pending.click(
            store,
            Click {
                uuid,
                name: "N",
                world,
                x,
                z,
                now,
                admin,
                can_claim: true,
                can_subdivide: true,
                budget: None,
                mode: ShovelMode::Subdivide,
            },
        )
    }

    fn parent_claim(store: &mut ClaimStore) -> ClaimId {
        store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 30, 30),
                0,
                None,
            )
            .unwrap()
    }

    #[test]
    fn subdivide_first_click_outside_own_claims_is_not_your_claim() {
        let mut store = ClaimStore::default();
        parent_claim(&mut store);
        let mut pending = PendingCorners::default();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 100, 100, 0, false);
        assert!(matches!(out, ShovelOutcome::NotYourClaim));
        assert!(pending.get("owner", 0).is_none());
        store
            .try_create(
                "w".into(),
                "other".into(),
                "B".into(),
                Rect::from_corners(100, 100, 120, 120),
                0,
                None,
            )
            .unwrap();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 110, 110, 0, false);
        assert!(matches!(out, ShovelOutcome::NotYourClaim));
    }

    #[test]
    fn subdivide_first_click_inside_own_parent_is_first_corner() {
        let mut store = ClaimStore::default();
        parent_claim(&mut store);
        let mut pending = PendingCorners::default();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 5, 5, 0, false);
        assert!(matches!(out, ShovelOutcome::FirstCorner));
        assert!(matches!(
            pending.get("owner", 0).map(|s| s.action),
            Some(PendingAction::NewChild(_))
        ));
    }

    #[test]
    fn subdivide_second_click_creates_child() {
        let mut store = ClaimStore::default();
        let p = parent_claim(&mut store);
        let mut pending = PendingCorners::default();
        sub_click(&mut pending, &mut store, "owner", "w", 5, 5, 0, false);
        let out = sub_click(&mut pending, &mut store, "owner", "w", 10, 10, 1, false);
        let id = match out {
            ShovelOutcome::CreatedChild(id) => id,
            other => panic!("expected CreatedChild, got {other:?}"),
        };
        let child = store.claims.get(&id).unwrap();
        assert_eq!(child.parent_id, Some(p));
        assert_eq!(
            (child.min_x, child.min_z, child.max_x, child.max_z),
            (5, 5, 10, 10)
        );
        assert!(pending.get("owner", 1).is_none());
    }

    #[test]
    fn subdivide_first_click_inside_existing_child_is_inside_claim() {
        let mut store = ClaimStore::default();
        let p = parent_claim(&mut store);
        store
            .try_create_child(p, Rect::from_corners(5, 5, 15, 15), 0)
            .unwrap();
        let mut pending = PendingCorners::default();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 10, 10, 0, false);
        assert!(matches!(out, ShovelOutcome::InsideClaim { .. }));
        assert!(pending.get("owner", 0).is_none());
    }

    #[test]
    fn subdivide_corner_of_parent_starts_resize() {
        let mut store = ClaimStore::default();
        let p = parent_claim(&mut store);
        let mut pending = PendingCorners::default();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 30, 30, 0, false);
        assert!(matches!(out, ShovelOutcome::ResizeStarted(i) if i == p));
        let out = sub_click(&mut pending, &mut store, "owner", "w", 40, 40, 1, false);
        assert!(matches!(out, ShovelOutcome::Resized(i) if i == p));
        assert_eq!(store.claims.get(&p).map(|c| c.max_x), Some(40));
    }

    #[test]
    fn subdivide_corner_of_child_resizes_that_child() {
        let mut store = ClaimStore::default();
        let p = parent_claim(&mut store);
        let c = store
            .try_create_child(p, Rect::from_corners(5, 5, 15, 15), 0)
            .unwrap();
        let mut pending = PendingCorners::default();
        let out = sub_click(&mut pending, &mut store, "owner", "w", 15, 15, 0, false);
        assert!(matches!(out, ShovelOutcome::ResizeStarted(i) if i == c));
        let out = sub_click(&mut pending, &mut store, "owner", "w", 20, 20, 1, false);
        assert!(matches!(out, ShovelOutcome::Resized(i) if i == c));
        assert_eq!(store.claims.get(&c).map(|c| c.max_x), Some(20));
    }

    #[test]
    fn subdivide_failed_child_keeps_pending() {
        let mut store = ClaimStore::default();
        let p = parent_claim(&mut store);
        store
            .try_create_child(p, Rect::from_corners(20, 20, 28, 28), 0)
            .unwrap();
        let mut pending = PendingCorners::default();
        sub_click(&mut pending, &mut store, "owner", "w", 5, 5, 0, false);
        let out = sub_click(&mut pending, &mut store, "owner", "w", 25, 25, 1, false);
        assert!(matches!(
            out,
            ShovelOutcome::Failed(ClaimError::Overlaps { .. })
        ));
        assert!(matches!(
            pending.get("owner", 1).map(|s| s.action),
            Some(PendingAction::NewChild(_))
        ));
        let out = sub_click(&mut pending, &mut store, "owner", "w", 12, 12, 2, false);
        assert!(matches!(out, ShovelOutcome::CreatedChild(_)));
    }

    #[test]
    fn subdivide_admin_may_carve_another_players_claim() {
        let mut store = ClaimStore::default();
        let p = store
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 30, 30),
                0,
                None,
            )
            .unwrap();
        let mut pending = PendingCorners::default();
        sub_click(&mut pending, &mut store, "admin", "w", 5, 5, 0, true);
        let out = sub_click(&mut pending, &mut store, "admin", "w", 10, 10, 1, true);
        let id = match out {
            ShovelOutcome::CreatedChild(id) => id,
            other => panic!("expected CreatedChild, got {other:?}"),
        };
        let child = store.claims.get(&id).unwrap();
        assert_eq!(child.parent_id, Some(p));
        assert_eq!(child.owner, "owner");
    }

    fn store_with_claim() -> (ClaimStore, ClaimId) {
        let mut store = ClaimStore::default();
        let rect = Rect::from_corners(0, 0, 20, 20);
        let id = store
            .try_create("w".into(), "alice".into(), "Alice".into(), rect, 0, None)
            .unwrap();
        (store, id)
    }

    fn click_at(uuid: &str, x: i32, z: i32, admin: bool, mode: ShovelMode) -> Click<'_> {
        Click {
            uuid,
            name: uuid,
            world: "w",
            x,
            z,
            now: 0,
            admin,
            can_claim: true,
            can_subdivide: true,
            budget: None,
            mode,
        }
    }

    #[test]
    fn resize_is_dropped_after_the_claim_changes_owner() {
        let (mut store, id) = store_with_claim();
        let mut pending = PendingCorners::default();
        let basic = ShovelMode::Basic;
        let out = pending.click(&mut store, click_at("alice", 20, 20, false, basic));
        assert_eq!(out, ShovelOutcome::ResizeStarted(id));
        store.claims.get_mut(&id).unwrap().owner = "bob".into();

        pending.click(&mut store, click_at("alice", 12, 12, false, basic));
        assert_eq!(store.claims[&id].rect(), Rect::from_corners(0, 0, 20, 20));
        assert!(pending.get("alice", 0).is_none());
    }

    #[test]
    fn resize_is_dropped_after_admin_bypass_is_turned_off() {
        let (mut store, id) = store_with_claim();
        let mut pending = PendingCorners::default();
        let basic = ShovelMode::Basic;
        let out = pending.click(&mut store, click_at("op", 20, 20, true, basic));
        assert_eq!(out, ShovelOutcome::ResizeStarted(id));

        pending.click(&mut store, click_at("op", 12, 12, false, basic));
        assert_eq!(store.claims[&id].rect(), Rect::from_corners(0, 0, 20, 20));
    }

    #[test]
    fn subdivision_is_dropped_after_the_claim_changes_owner() {
        let (mut store, id) = store_with_claim();
        let mut pending = PendingCorners::default();
        let subdivide = ShovelMode::Subdivide;
        let out = pending.click(&mut store, click_at("alice", 5, 5, false, subdivide));
        assert_eq!(out, ShovelOutcome::FirstCorner);
        store.claims.get_mut(&id).unwrap().owner = "bob".into();

        let out = pending.click(&mut store, click_at("alice", 10, 10, false, subdivide));
        assert_eq!(out, ShovelOutcome::NotYourClaim);
        assert!(store.children_of(id).is_empty());
    }

    #[test]
    fn shovel_needs_the_claim_permission() {
        let (mut store, id) = store_with_claim();
        let mut pending = PendingCorners::default();
        let denied = |x, z| Click {
            can_claim: false,
            ..click_at("alice", x, z, false, ShovelMode::Basic)
        };
        let out = pending.click(&mut store, denied(50, 50));
        assert_eq!(out, ShovelOutcome::NoPermission);
        let out = pending.click(&mut store, denied(20, 20));
        assert_eq!(out, ShovelOutcome::NoPermission);
        assert!(pending.get("alice", 0).is_none());

        let allowed = click_at("alice", 20, 20, false, ShovelMode::Basic);
        pending.click(&mut store, allowed);
        let out = pending.click(&mut store, denied(30, 30));
        assert_eq!(out, ShovelOutcome::NoPermission);
        assert!(pending.get("alice", 0).is_none());
        assert_eq!(store.claims[&id].max_x, 20);
    }

    #[test]
    fn plots_need_the_subdivide_permission() {
        let (mut store, id) = store_with_claim();
        let plot = store
            .try_create_child(id, Rect::from_corners(2, 2, 8, 8), 0)
            .unwrap();
        let mut pending = PendingCorners::default();
        let denied = |x, z, mode| Click {
            can_subdivide: false,
            ..click_at("alice", x, z, false, mode)
        };
        for (x, z) in [(12, 12), (8, 8)] {
            let out = pending.click(&mut store, denied(x, z, ShovelMode::Subdivide));
            assert_eq!(out, ShovelOutcome::NoPermission);
        }
        let out = pending.click(&mut store, denied(20, 20, ShovelMode::Basic));
        assert_eq!(out, ShovelOutcome::ResizeStarted(id));
        assert_eq!(store.claims[&plot].max_x, 8);
    }
}
