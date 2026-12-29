use std::collections::HashMap;

use serde::{Deserialize, Serialize};

pub type ClaimId = u64;

pub const MIN_SIDE: i64 = 5;
pub const MIN_AREA: i64 = 100;
pub const MAX_SIDE: i64 = 512;
pub const MAX_AREA: i64 = 65_536;
pub const MAX_CLAIMS_PER_PLAYER: usize = 20;
pub const MAX_CHILDREN_PER_PARENT: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TrustLevel {
    Access,
    Container,
    Build,
    Manage,
}

impl TrustLevel {
    pub fn parse(s: &str) -> Option<TrustLevel> {
        match s.to_ascii_lowercase().as_str() {
            "access" => Some(TrustLevel::Access),
            "container" => Some(TrustLevel::Container),
            "build" => Some(TrustLevel::Build),
            "manage" => Some(TrustLevel::Manage),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TrustLevel::Access => "access",
            TrustLevel::Container => "container",
            TrustLevel::Build => "build",
            TrustLevel::Manage => "manage",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub min_x: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_z: i32,
}

impl Rect {
    pub fn from_corners(x1: i32, z1: i32, x2: i32, z2: i32) -> Self {
        Self {
            min_x: x1.min(x2),
            min_z: z1.min(z2),
            max_x: x1.max(x2),
            max_z: z1.max(z2),
        }
    }

    pub fn around(x: i32, z: i32, radius: i32) -> Self {
        Self {
            min_x: x - radius,
            min_z: z - radius,
            max_x: x + radius,
            max_z: z + radius,
        }
    }

    pub fn width(self) -> i64 {
        i64::from(self.max_x) - i64::from(self.min_x) + 1
    }

    pub fn length(self) -> i64 {
        i64::from(self.max_z) - i64::from(self.min_z) + 1
    }

    pub fn area(self) -> i64 {
        self.width().saturating_mul(self.length())
    }

    pub fn contains(self, x: i32, z: i32) -> bool {
        (self.min_x..=self.max_x).contains(&x) && (self.min_z..=self.max_z).contains(&z)
    }

    pub fn encloses(self, other: Rect) -> bool {
        self.contains(other.min_x, other.min_z) && self.contains(other.max_x, other.max_z)
    }

    pub fn intersects(self, other: Rect) -> bool {
        self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_z <= other.max_z
            && self.max_z >= other.min_z
    }

    fn chunks(self) -> impl Iterator<Item = (i32, i32)> {
        let chunks_z = (self.min_z >> 4)..=(self.max_z >> 4);
        ((self.min_x >> 4)..=(self.max_x >> 4))
            .flat_map(move |cx| chunks_z.clone().map(move |cz| (cx, cz)))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claim {
    pub id: ClaimId,
    pub world: String,
    pub min_x: i32,
    pub min_z: i32,
    pub max_x: i32,
    pub max_z: i32,
    pub owner: String,
    pub owner_name: String,
    #[serde(default)]
    pub trusts: HashMap<String, TrustLevel>,
    #[serde(default)]
    pub created_at_epoch_s: u64,
    #[serde(default)]
    pub parent_id: Option<ClaimId>,
    #[serde(default)]
    pub inherit_nothing: bool,
    #[serde(default)]
    pub explosions_allowed: bool,
}

impl Claim {
    pub fn rect(&self) -> Rect {
        Rect {
            min_x: self.min_x,
            min_z: self.min_z,
            max_x: self.max_x,
            max_z: self.max_z,
        }
    }

    pub fn contains(&self, world: &str, x: i32, z: i32) -> bool {
        self.world == world && self.rect().contains(x, z)
    }

    pub fn width(&self) -> i64 {
        self.rect().width()
    }

    pub fn length(&self) -> i64 {
        self.rect().length()
    }

    pub fn area(&self) -> i64 {
        self.rect().area()
    }

    pub fn is_owner(&self, uuid: &str) -> bool {
        self.owner == uuid
    }

    pub fn is_subdivision(&self) -> bool {
        self.parent_id.is_some()
    }

    pub fn top_level_id(&self) -> ClaimId {
        self.parent_id.unwrap_or(self.id)
    }

    pub fn effective_trust(&self, uuid: &str) -> Option<TrustLevel> {
        if self.is_owner(uuid) {
            return Some(TrustLevel::Manage);
        }
        let explicit = self.trusts.get(uuid).copied();
        let public = self.trusts.get("public").copied();
        explicit.max(public)
    }

    pub fn opposite_corner(&self, x: i32, z: i32) -> Option<(i32, i32)> {
        let opposite = |value, min, max| match value {
            _ if value == min => Some(max),
            _ if value == max => Some(min),
            _ => None,
        };
        Some((
            opposite(x, self.min_x, self.max_x)?,
            opposite(z, self.min_z, self.max_z)?,
        ))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimError {
    TooSmall { width: i64, length: i64 },
    TooBig { width: i64, length: i64 },
    Overlaps { other_owner: String },
    TooMany { limit: usize },
    NotFound,
    InsufficientBlocks { needed: i64, available: i64 },
    OutsideParent,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ClaimStore {
    pub next_id: ClaimId,
    pub claims: HashMap<ClaimId, Claim>,
    #[serde(skip)]
    chunk_index: HashMap<(String, i32, i32), Vec<ClaimId>>,
    #[serde(skip)]
    chunk_index_any: HashMap<(i32, i32), Vec<ClaimId>>,
}

impl ClaimStore {
    pub fn rebuild_index(&mut self) {
        self.chunk_index.clear();
        self.chunk_index_any.clear();
        let entries: Vec<_> = self
            .claims
            .values()
            .map(|c| (c.id, c.world.clone(), c.rect()))
            .collect();
        for (id, world, rect) in entries {
            self.index_claim(id, &world, rect);
        }
    }

    fn index_claim(&mut self, id: ClaimId, world: &str, rect: Rect) {
        for (cx, cz) in rect.chunks() {
            self.chunk_index
                .entry((world.to_string(), cx, cz))
                .or_default()
                .push(id);
            self.chunk_index_any.entry((cx, cz)).or_default().push(id);
        }
    }

    fn deindex_claim(&mut self, id: ClaimId, world: &str, rect: Rect) {
        for (cx, cz) in rect.chunks() {
            remove_from_index(&mut self.chunk_index, &(world.to_string(), cx, cz), id);
            remove_from_index(&mut self.chunk_index_any, &(cx, cz), id);
        }
    }

    fn claims_in_chunk(&self, world: &str, cx: i32, cz: i32) -> impl Iterator<Item = &Claim> {
        self.resolve(self.chunk_index.get(&(world.to_string(), cx, cz)))
    }

    fn claims_near(&self, world: &str, rect: Rect) -> impl Iterator<Item = &Claim> {
        rect.chunks()
            .flat_map(move |(cx, cz)| self.claims_in_chunk(world, cx, cz))
    }

    fn resolve<'a>(&'a self, ids: Option<&'a Vec<ClaimId>>) -> impl Iterator<Item = &'a Claim> {
        ids.into_iter()
            .flatten()
            .filter_map(|id| self.claims.get(id))
    }

    pub fn claim_at(&self, world: &str, x: i32, z: i32) -> Option<&Claim> {
        self.claims_in_chunk(world, x >> 4, z >> 4)
            .filter(|c| c.rect().contains(x, z))
            .max_by_key(|c| c.is_subdivision())
    }

    pub fn claim_at_any_world(&self, x: i32, z: i32) -> Option<&Claim> {
        self.resolve(self.chunk_index_any.get(&(x >> 4, z >> 4)))
            .filter(|c| c.rect().contains(x, z))
            .max_by_key(|c| c.is_subdivision())
    }

    pub fn claim_within(&self, world: &str, x: i32, z: i32, radius: i32) -> Option<&Claim> {
        let area = Rect::around(x, z, radius);
        self.claims_near(world, area)
            .filter(|c| c.rect().intersects(area))
            .min_by_key(|c| self.explosions_allowed_for(c))
    }

    fn sorted_claims(&self, filter: impl Fn(&Claim) -> bool) -> Vec<&Claim> {
        let mut claims: Vec<_> = self.claims.values().filter(|c| filter(c)).collect();
        claims.sort_by_key(|c| c.id);
        claims
    }

    pub fn claims_of(&self, owner: &str) -> Vec<&Claim> {
        self.sorted_claims(|c| c.is_owner(owner))
    }

    pub fn top_level_claims_of(&self, owner: &str) -> Vec<&Claim> {
        self.sorted_claims(|c| c.is_owner(owner) && !c.is_subdivision())
    }

    pub fn children_of(&self, parent_id: ClaimId) -> Vec<&Claim> {
        self.sorted_claims(|c| c.parent_id == Some(parent_id))
    }

    pub fn used_blocks(&self, owner: &str) -> i64 {
        self.top_level_claims_of(owner)
            .iter()
            .map(|c| c.area())
            .sum()
    }

    pub fn effective_trust(&self, claim: &Claim, uuid: &str) -> Option<TrustLevel> {
        let own = claim.effective_trust(uuid);
        if claim.inherit_nothing {
            return own;
        }
        let inherited = claim
            .parent_id
            .and_then(|id| self.claims.get(&id))
            .and_then(|parent| parent.effective_trust(uuid));
        own.max(inherited)
    }

    pub fn allows(&self, claim: &Claim, uuid: &str, required: TrustLevel) -> bool {
        self.effective_trust(claim, uuid)
            .is_some_and(|level| level >= required)
    }

    pub fn explosions_allowed_for(&self, claim: &Claim) -> bool {
        claim
            .parent_id
            .and_then(|id| self.claims.get(&id))
            .unwrap_or(claim)
            .explosions_allowed
    }

    pub fn explosion_proof(&self, world: &str, x: i32, z: i32) -> bool {
        self.claim_at(world, x, z)
            .is_some_and(|c| !self.explosions_allowed_for(c))
    }

    pub fn liquid_blocked(&self, world: &str, x: i32, z: i32, sources: &[(i32, i32)]) -> bool {
        let Some(destination) = self.claim_at(world, x, z) else {
            return false;
        };
        let from_same_owner = sources.iter().any(|&(sx, sz)| {
            self.claim_at(world, sx, sz)
                .is_some_and(|source| source.owner == destination.owner)
        });
        !sources.is_empty() && !from_same_owner
    }

    pub fn try_create(
        &mut self,
        world: String,
        owner: String,
        owner_name: String,
        rect: Rect,
        now: u64,
        budget: Option<i64>,
    ) -> Result<ClaimId, ClaimError> {
        check_size(rect)?;
        check_limit(
            self.top_level_claims_of(&owner).len(),
            MAX_CLAIMS_PER_PLAYER,
        )?;
        check_budget(rect.area(), budget)?;
        check_overlap(self.claims_near(&world, rect), rect)?;
        Ok(self.insert(world, owner, owner_name, rect, now, None))
    }

    pub fn transfer(
        &mut self,
        id: ClaimId,
        owner: &str,
        owner_name: &str,
        budget: Option<i64>,
    ) -> Result<(), ClaimError> {
        let area = self.claims.get(&id).ok_or(ClaimError::NotFound)?.area();
        check_limit(self.top_level_claims_of(owner).len(), MAX_CLAIMS_PER_PLAYER)?;
        check_budget(area, budget)?;
        for claim in self.claims.values_mut() {
            if claim.top_level_id() == id {
                claim.owner = owner.to_string();
                claim.owner_name = owner_name.to_string();
                claim.trusts.clear();
            }
        }
        Ok(())
    }

    pub fn try_create_child(
        &mut self,
        parent_id: ClaimId,
        rect: Rect,
        now: u64,
    ) -> Result<ClaimId, ClaimError> {
        let parent = self
            .claims
            .get(&parent_id)
            .filter(|c| !c.is_subdivision())
            .ok_or(ClaimError::NotFound)?;
        if !parent.rect().encloses(rect) {
            return Err(ClaimError::OutsideParent);
        }
        let siblings = self.children_of(parent_id);
        check_limit(siblings.len(), MAX_CHILDREN_PER_PARENT)?;
        check_overlap(siblings.into_iter(), rect)?;

        let (world, owner, owner_name) = (
            parent.world.clone(),
            parent.owner.clone(),
            parent.owner_name.clone(),
        );
        Ok(self.insert(world, owner, owner_name, rect, now, Some(parent_id)))
    }

    fn insert(
        &mut self,
        world: String,
        owner: String,
        owner_name: String,
        rect: Rect,
        now: u64,
        parent_id: Option<ClaimId>,
    ) -> ClaimId {
        let id = self.next_id;
        self.next_id += 1;
        self.index_claim(id, &world, rect);
        self.claims.insert(
            id,
            Claim {
                id,
                world,
                min_x: rect.min_x,
                min_z: rect.min_z,
                max_x: rect.max_x,
                max_z: rect.max_z,
                owner,
                owner_name,
                trusts: HashMap::new(),
                created_at_epoch_s: now,
                parent_id,
                inherit_nothing: false,
                explosions_allowed: false,
            },
        );
        id
    }

    pub fn try_resize(
        &mut self,
        id: ClaimId,
        rect: Rect,
        budget: Option<i64>,
    ) -> Result<(), ClaimError> {
        let claim = self.claims.get(&id).ok_or(ClaimError::NotFound)?;
        match claim.parent_id {
            Some(parent_id) => self.check_child_resize(claim, parent_id, rect)?,
            None => self.check_top_level_resize(claim, rect, budget)?,
        }

        let (world, old_rect) = (claim.world.clone(), claim.rect());
        self.deindex_claim(id, &world, old_rect);
        self.index_claim(id, &world, rect);
        let claim = self.claims.get_mut(&id).expect("checked above");
        claim.min_x = rect.min_x;
        claim.min_z = rect.min_z;
        claim.max_x = rect.max_x;
        claim.max_z = rect.max_z;
        Ok(())
    }

    fn check_child_resize(
        &self,
        claim: &Claim,
        parent_id: ClaimId,
        rect: Rect,
    ) -> Result<(), ClaimError> {
        let parent = self.claims.get(&parent_id).ok_or(ClaimError::NotFound)?;
        if !parent.rect().encloses(rect) {
            return Err(ClaimError::OutsideParent);
        }
        let siblings = self.children_of(parent_id);
        check_overlap(siblings.into_iter().filter(|c| c.id != claim.id), rect)
    }

    fn check_top_level_resize(
        &self,
        claim: &Claim,
        rect: Rect,
        budget: Option<i64>,
    ) -> Result<(), ClaimError> {
        check_size(rect)?;
        check_budget(rect.area() - claim.area(), budget)?;
        let children = self.children_of(claim.id);
        if !children.iter().all(|child| rect.encloses(child.rect())) {
            return Err(ClaimError::OutsideParent);
        }
        let others = self
            .claims_near(&claim.world, rect)
            .filter(|c| c.top_level_id() != claim.id);
        check_overlap(others, rect)
    }

    pub fn remove(&mut self, id: ClaimId) -> Option<Claim> {
        let claim = self.claims.remove(&id)?;
        self.deindex_claim(id, &claim.world, claim.rect());
        let children: Vec<_> = self.children_of(id).iter().map(|c| c.id).collect();
        for child in children {
            self.remove(child);
        }
        Some(claim)
    }

    #[cfg(test)]
    fn clear_index_for_test(&mut self) {
        self.chunk_index.clear();
        self.chunk_index_any.clear();
    }
}

fn remove_from_index<K: std::hash::Hash + Eq>(
    index: &mut HashMap<K, Vec<ClaimId>>,
    key: &K,
    id: ClaimId,
) {
    if let Some(ids) = index.get_mut(key) {
        ids.retain(|&other| other != id);
        if ids.is_empty() {
            index.remove(key);
        }
    }
}

fn check_size(rect: Rect) -> Result<(), ClaimError> {
    let (width, length, area) = (rect.width(), rect.length(), rect.area());
    if width < MIN_SIDE || length < MIN_SIDE || area < MIN_AREA {
        return Err(ClaimError::TooSmall { width, length });
    }
    if width > MAX_SIDE || length > MAX_SIDE || area > MAX_AREA {
        return Err(ClaimError::TooBig { width, length });
    }
    Ok(())
}

fn check_limit(count: usize, limit: usize) -> Result<(), ClaimError> {
    if count >= limit {
        return Err(ClaimError::TooMany { limit });
    }
    Ok(())
}

fn check_budget(needed: i64, budget: Option<i64>) -> Result<(), ClaimError> {
    match budget {
        Some(available) if needed > available => {
            Err(ClaimError::InsufficientBlocks { needed, available })
        }
        _ => Ok(()),
    }
}

fn check_overlap<'a>(
    mut others: impl Iterator<Item = &'a Claim>,
    rect: Rect,
) -> Result<(), ClaimError> {
    match others.find(|c| c.rect().intersects(rect)) {
        Some(other) => Err(ClaimError::Overlaps {
            other_owner: other.owner_name.clone(),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_around_is_centered() {
        assert_eq!(Rect::around(0, 0, 3), Rect::from_corners(-3, -3, 3, 3));
        assert_eq!(Rect::around(10, 20, 5), Rect::from_corners(5, 15, 15, 25));
    }

    fn claim(world: &str, min_x: i32, min_z: i32, max_x: i32, max_z: i32) -> Claim {
        Claim {
            id: 1,
            world: world.into(),
            min_x,
            min_z,
            max_x,
            max_z,
            owner: "owner-uuid".into(),
            owner_name: "Owner".into(),
            trusts: std::collections::HashMap::new(),
            created_at_epoch_s: 0,
            parent_id: None,
            inherit_nothing: false,
            explosions_allowed: false,
        }
    }

    #[test]
    fn opposite_corner_matches_only_exact_corners() {
        let c = claim("w", 0, 0, 9, 9);
        assert_eq!(c.opposite_corner(0, 0), Some((9, 9)));
        assert_eq!(c.opposite_corner(9, 9), Some((0, 0)));
        assert_eq!(c.opposite_corner(0, 9), Some((9, 0)));
        assert_eq!(c.opposite_corner(9, 0), Some((0, 9)));
        assert_eq!(c.opposite_corner(5, 5), None);
        assert_eq!(c.opposite_corner(0, 5), None);
    }

    #[test]
    fn try_resize_grows_shrinks_and_updates_index() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        s.try_resize(id, Rect::from_corners(0, 0, 29, 29), None)
            .unwrap();
        assert!(s.claim_at("w", 25, 25).is_some());
        s.try_resize(id, Rect::from_corners(0, 0, 9, 9), None)
            .unwrap();
        assert!(s.claim_at("w", 25, 25).is_none());
        assert!(s.claim_at("w", 5, 5).is_some());
    }

    #[test]
    fn try_resize_validates_size_overlap_and_existence() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(20, 0, 29, 9),
            0,
            None,
        )
        .unwrap();
        assert!(matches!(
            s.try_resize(id, Rect::from_corners(0, 0, 3, 3), None),
            Err(ClaimError::TooSmall { .. })
        ));
        assert!(matches!(
            s.try_resize(id, Rect::from_corners(0, 0, 600, 9), None),
            Err(ClaimError::TooBig { .. })
        ));
        assert!(matches!(
            s.try_resize(id, Rect::from_corners(0, 0, 25, 9), None),
            Err(ClaimError::Overlaps { .. })
        ));
        s.try_resize(id, Rect::from_corners(0, 0, 15, 15), None)
            .unwrap();
        assert!(matches!(
            s.try_resize(9999, Rect::from_corners(0, 0, 9, 9), None),
            Err(ClaimError::NotFound)
        ));
    }

    #[test]
    fn contains_is_inclusive_on_all_edges() {
        let c = claim("w", 0, 0, 9, 9);
        assert!(c.contains("w", 0, 0));
        assert!(c.contains("w", 9, 9));
        assert!(c.contains("w", 0, 9));
        assert!(c.contains("w", 9, 0));
        assert!(c.contains("w", 5, 0));
        assert!(c.contains("w", 0, 5));
        assert!(c.contains("w", 9, 5));
        assert!(c.contains("w", 5, 9));
        assert!(!c.contains("w", -1, 0));
        assert!(!c.contains("w", 10, 0));
        assert!(!c.contains("w", 0, 10));
        assert!(!c.contains("other", 5, 5));
    }

    #[test]
    fn dimensions() {
        let c = claim("w", 0, 0, 9, 4);
        assert_eq!(c.width(), 10);
        assert_eq!(c.length(), 5);
        assert_eq!(c.area(), 50);
    }

    #[test]
    fn effective_trust_owner_is_manage() {
        let c = claim("w", 0, 0, 9, 9);
        assert_eq!(c.effective_trust("owner-uuid"), Some(TrustLevel::Manage));
    }

    #[test]
    fn effective_trust_explicit_and_public() {
        let mut c = claim("w", 0, 0, 9, 9);
        c.trusts.insert("alice".into(), TrustLevel::Container);
        assert_eq!(c.effective_trust("alice"), Some(TrustLevel::Container));
        assert_eq!(c.effective_trust("bob"), None);
        c.trusts.insert("public".into(), TrustLevel::Access);
        assert_eq!(c.effective_trust("bob"), Some(TrustLevel::Access));
        assert_eq!(c.effective_trust("alice"), Some(TrustLevel::Container));
        c.trusts.insert("carol".into(), TrustLevel::Access);
        c.trusts.insert("public".into(), TrustLevel::Build);
        assert_eq!(c.effective_trust("carol"), Some(TrustLevel::Build));
    }

    #[test]
    fn allows_respects_ordering() {
        let mut c = claim("w", 0, 0, 9, 9);
        c.trusts.insert("alice".into(), TrustLevel::Build);
        assert!(c.effective_trust("alice") >= Some(TrustLevel::Access));
        assert!(c.effective_trust("alice") >= Some(TrustLevel::Container));
        assert!(c.effective_trust("alice") >= Some(TrustLevel::Build));
        assert!(c.effective_trust("alice") < Some(TrustLevel::Manage));
        assert!(c.effective_trust("owner-uuid") >= Some(TrustLevel::Manage));
        assert!(c.effective_trust("bob") < Some(TrustLevel::Access));
    }

    #[test]
    fn is_owner_works() {
        let c = claim("w", 0, 0, 9, 9);
        assert!(c.is_owner("owner-uuid"));
        assert!(!c.is_owner("someone"));
    }

    #[test]
    fn trust_level_parse_and_order() {
        assert_eq!(TrustLevel::parse("container"), Some(TrustLevel::Container));
        assert_eq!(TrustLevel::parse("Build"), Some(TrustLevel::Build));
        assert_eq!(TrustLevel::parse("ACCESS"), Some(TrustLevel::Access));
        assert_eq!(TrustLevel::parse("manage"), Some(TrustLevel::Manage));
        assert_eq!(TrustLevel::parse("bogus"), None);
        assert!(TrustLevel::Access < TrustLevel::Container);
        assert!(TrustLevel::Container < TrustLevel::Build);
        assert!(TrustLevel::Build < TrustLevel::Manage);
        assert_eq!(TrustLevel::Container.name(), "container");
    }

    #[test]
    fn try_create_normalizes_corners() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(9, 9, 0, 0),
                0,
                None,
            )
            .unwrap();
        let c = s.claims.get(&id).unwrap();
        assert_eq!((c.min_x, c.min_z, c.max_x, c.max_z), (0, 0, 9, 9));
    }

    #[test]
    fn try_create_rejects_too_small_by_side() {
        let mut s = ClaimStore::default();
        let err = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 3, 9),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooSmall { .. }));
    }

    #[test]
    fn try_create_rejects_too_small_by_area() {
        let mut s = ClaimStore::default();
        let err = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 4, 4),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooSmall { .. }));
    }

    #[test]
    fn try_create_accepts_ten_by_ten() {
        let mut s = ClaimStore::default();
        assert!(
            s.try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn overlap_rejected_including_edge_touch() {
        let mut s = ClaimStore::default();
        s.try_create(
            "w".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
        let err = s
            .try_create(
                "w".into(),
                "u2".into(),
                "B".into(),
                Rect::from_corners(9, 9, 20, 20),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::Overlaps { .. }));
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(10, 0, 19, 9),
            0,
            None,
        )
        .unwrap();
    }

    #[test]
    fn same_rectangle_different_world_is_allowed() {
        let mut s = ClaimStore::default();
        s.try_create(
            "overworld".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
        s.try_create(
            "nether".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
    }

    #[test]
    fn enforces_max_claims_per_player() {
        let mut s = ClaimStore::default();
        for i in 0..MAX_CLAIMS_PER_PLAYER as i32 {
            let base = i * 20;
            s.try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(base, 0, base + 9, 9),
                0,
                None,
            )
            .unwrap();
        }
        let base = MAX_CLAIMS_PER_PLAYER as i32 * 20;
        let err = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(base, 0, base + 9, 9),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooMany { .. }));
        assert!(
            s.try_create(
                "w".into(),
                "u2".into(),
                "B".into(),
                Rect::from_corners(base, 0, base + 9, 9),
                0,
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn ids_increment() {
        let mut s = ClaimStore::default();
        let a = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let b = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(20, 0, 29, 9),
                0,
                None,
            )
            .unwrap();
        assert_ne!(a, b);
        assert_eq!(s.next_id, 2);
    }

    #[test]
    fn claim_at_spans_multiple_chunks() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 40, 40),
                0,
                None,
            )
            .unwrap();
        assert_eq!(s.claim_at("w", 0, 0).map(|c| c.id), Some(id));
        assert_eq!(s.claim_at("w", 40, 40).map(|c| c.id), Some(id));
        assert_eq!(s.claim_at("w", 20, 33).map(|c| c.id), Some(id));
        assert!(s.claim_at("w", 41, 41).is_none());
        assert!(s.claim_at("other", 0, 0).is_none());
    }

    #[test]
    fn claims_of_lists_owner_claims() {
        let mut s = ClaimStore::default();
        s.try_create(
            "w".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
        s.try_create(
            "w".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(20, 0, 29, 9),
            0,
            None,
        )
        .unwrap();
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(40, 0, 49, 9),
            0,
            None,
        )
        .unwrap();
        assert_eq!(s.claims_of("u1").len(), 2);
        assert_eq!(s.claims_of("u2").len(), 1);
        assert_eq!(s.claims_of("nobody").len(), 0);
    }

    #[test]
    fn remove_then_claim_at_is_none() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let removed = s.remove(id).unwrap();
        assert_eq!(removed.id, id);
        assert!(s.claim_at("w", 5, 5).is_none());
        assert!(s.remove(id).is_none());
    }

    #[test]
    fn rebuild_index_restores_lookup() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 40, 40),
                0,
                None,
            )
            .unwrap();
        s.clear_index_for_test();
        assert!(s.claim_at("w", 20, 20).is_none());
        s.rebuild_index();
        assert_eq!(s.claim_at("w", 20, 20).map(|c| c.id), Some(id));
    }

    #[test]
    fn min_area_boundary() {
        let mut s = ClaimStore::default();
        s.try_create(
            "w".into(),
            "u1".into(),
            "A".into(),
            Rect::from_corners(0, 0, 4, 19),
            0,
            None,
        )
        .unwrap();
        let err = s
            .try_create(
                "w".into(),
                "u2".into(),
                "B".into(),
                Rect::from_corners(100, 0, 104, 18),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooSmall { .. }));
    }

    #[test]
    fn max_size_boundary() {
        let mut s = ClaimStore::default();
        let err = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 512, 4),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooBig { .. }));
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(0, 1000, 511, 1127),
            0,
            None,
        )
        .unwrap();
        let err = s
            .try_create(
                "w".into(),
                "u3".into(),
                "C".into(),
                Rect::from_corners(0, 5000, 511, 5128),
                0,
                None,
            )
            .unwrap_err();
        assert!(matches!(err, ClaimError::TooBig { .. }));
    }

    #[test]
    fn negative_coordinates_index_and_lookup() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(-40, -40, -1, -1),
                0,
                None,
            )
            .unwrap();
        assert_eq!(s.claim_at("w", -40, -40).map(|c| c.id), Some(id));
        assert_eq!(s.claim_at("w", -1, -1).map(|c| c.id), Some(id));
        assert_eq!(s.claim_at("w", -20, -33).map(|c| c.id), Some(id));
        assert!(s.claim_at("w", 0, 0).is_none());
        s.clear_index_for_test();
        s.rebuild_index();
        assert_eq!(s.claim_at("w", -20, -20).map(|c| c.id), Some(id));
    }

    #[test]
    fn claim_at_any_world_uses_index() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "nether".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(-40, -40, 40, 40),
                0,
                None,
            )
            .unwrap();
        assert_eq!(s.claim_at_any_world(-40, -40).map(|c| c.id), Some(id));
        assert_eq!(s.claim_at_any_world(0, 0).map(|c| c.id), Some(id));
        assert!(s.claim_at_any_world(41, 41).is_none());
        s.remove(id);
        assert!(s.claim_at_any_world(0, 0).is_none());
    }
    #[test]
    fn budget_enforced_on_create_and_resize() {
        let mut s = ClaimStore::default();
        let err = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                Some(99),
            )
            .unwrap_err();
        assert!(matches!(
            err,
            ClaimError::InsufficientBlocks {
                needed: 100,
                available: 99
            }
        ));
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                Some(100),
            )
            .unwrap();
        let err = s
            .try_resize(id, Rect::from_corners(0, 0, 9, 19), Some(99))
            .unwrap_err();
        assert!(matches!(
            err,
            ClaimError::InsufficientBlocks {
                needed: 100,
                available: 99
            }
        ));
        s.try_resize(id, Rect::from_corners(0, 0, 9, 19), Some(100))
            .unwrap();
        s.try_resize(id, Rect::from_corners(0, 0, 9, 9), Some(0))
            .unwrap();
    }

    #[test]
    fn child_created_inside_parent_inherits_world_and_owner() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "Alice".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(2, 2, 8, 8), 0)
            .unwrap();
        let child = s.claims.get(&c).unwrap();
        assert_eq!(child.parent_id, Some(p));
        assert_eq!(child.world, "w");
        assert_eq!(child.owner, "u1");
        assert_eq!(child.owner_name, "Alice");
        assert!(!child.inherit_nothing);
    }

    #[test]
    fn child_straddling_parent_border_is_rejected() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        assert!(matches!(
            s.try_create_child(p, Rect::from_corners(10, 10, 25, 15), 0),
            Err(ClaimError::OutsideParent)
        ));
        assert!(matches!(
            s.try_create_child(p, Rect::from_corners(-1, 5, 5, 5), 0),
            Err(ClaimError::OutsideParent)
        ));
        assert!(
            s.try_create_child(p, Rect::from_corners(0, 0, 5, 5), 0)
                .is_ok()
        );
    }

    #[test]
    fn sibling_children_may_not_overlap_edge_touch_counts() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 30, 30),
                0,
                None,
            )
            .unwrap();
        s.try_create_child(p, Rect::from_corners(0, 0, 10, 10), 0)
            .unwrap();
        assert!(matches!(
            s.try_create_child(p, Rect::from_corners(10, 10, 20, 20), 0),
            Err(ClaimError::Overlaps { .. })
        ));
        assert!(
            s.try_create_child(p, Rect::from_corners(11, 0, 20, 10), 0)
                .is_ok()
        );
    }

    #[test]
    fn children_cannot_have_children_and_parent_must_exist() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 30, 30),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(1, 1, 10, 10), 0)
            .unwrap();
        assert!(matches!(
            s.try_create_child(c, Rect::from_corners(2, 2, 5, 5), 0),
            Err(ClaimError::NotFound)
        ));
        assert!(matches!(
            s.try_create_child(9999, Rect::from_corners(2, 2, 5, 5), 0),
            Err(ClaimError::NotFound)
        ));
    }

    #[test]
    fn enforces_child_limit_per_parent() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 199, 4),
                0,
                None,
            )
            .unwrap();
        for i in 0..MAX_CHILDREN_PER_PARENT as i32 {
            let x = i * 2;
            s.try_create_child(p, Rect::from_corners(x, 0, x + 1, 0), 0)
                .unwrap();
        }
        let x = MAX_CHILDREN_PER_PARENT as i32 * 2;
        assert!(matches!(
            s.try_create_child(p, Rect::from_corners(x, 0, x + 1, 0), 0),
            Err(ClaimError::TooMany { limit }) if limit == MAX_CHILDREN_PER_PARENT
        ));
    }

    #[test]
    fn claim_at_prefers_child_then_parent() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(5, 5, 10, 10), 0)
            .unwrap();
        assert_eq!(s.claim_at("w", 7, 7).map(|c| c.id), Some(c));
        assert_eq!(s.claim_at("w", 15, 15).map(|c| c.id), Some(p));
        assert_eq!(s.claim_at_any_world(7, 7).map(|c| c.id), Some(c));
        assert_eq!(s.claim_at_any_world(15, 15).map(|c| c.id), Some(p));
    }

    #[test]
    fn allows_inherits_parent_trust_unless_restricted() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(5, 5, 10, 10), 0)
            .unwrap();
        s.claims
            .get_mut(&p)
            .unwrap()
            .trusts
            .insert("bob".into(), TrustLevel::Build);

        assert!(s.allows(s.claims.get(&c).unwrap(), "owner", TrustLevel::Manage));
        assert!(s.allows(s.claims.get(&c).unwrap(), "bob", TrustLevel::Build));
        assert!(!s.allows(s.claims.get(&c).unwrap(), "bob", TrustLevel::Manage));
        assert!(!s.allows(s.claims.get(&c).unwrap(), "eve", TrustLevel::Access));

        s.claims
            .get_mut(&c)
            .unwrap()
            .trusts
            .insert("carol".into(), TrustLevel::Container);
        assert!(s.allows(s.claims.get(&c).unwrap(), "carol", TrustLevel::Container));

        s.claims.get_mut(&c).unwrap().inherit_nothing = true;
        assert!(!s.allows(s.claims.get(&c).unwrap(), "bob", TrustLevel::Build));
        assert!(s.allows(s.claims.get(&c).unwrap(), "carol", TrustLevel::Container));
        assert!(s.allows(s.claims.get(&c).unwrap(), "owner", TrustLevel::Manage));
    }

    #[test]
    fn allows_on_top_level_matches_claim_allows() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        s.claims
            .get_mut(&p)
            .unwrap()
            .trusts
            .insert("bob".into(), TrustLevel::Access);
        let c = s.claims.get(&p).unwrap();
        assert_eq!(
            s.allows(c, "bob", TrustLevel::Access),
            c.effective_trust("bob") >= Some(TrustLevel::Access)
        );
        assert!(s.allows(c, "bob", TrustLevel::Access));
        assert!(!s.allows(c, "bob", TrustLevel::Build));
    }

    #[test]
    fn removing_parent_cascades_children() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c1 = s
            .try_create_child(p, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        let c2 = s
            .try_create_child(p, Rect::from_corners(6, 6, 9, 9), 0)
            .unwrap();
        assert_eq!(s.children_of(p).len(), 2);
        let removed = s.remove(p).unwrap();
        assert_eq!(removed.id, p);
        assert!(!s.claims.contains_key(&c1));
        assert!(!s.claims.contains_key(&c2));
        assert!(s.claim_at("w", 3, 3).is_none());
        assert!(s.claim_at("w", 8, 8).is_none());
    }

    #[test]
    fn removing_child_leaves_parent() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        s.remove(c).unwrap();
        assert!(s.claims.contains_key(&p));
        assert_eq!(s.claim_at("w", 3, 3).map(|c| c.id), Some(p));
        assert_eq!(s.children_of(p).len(), 0);
    }

    #[test]
    fn parent_resize_must_keep_children_inside() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        s.try_create_child(p, Rect::from_corners(10, 10, 18, 18), 0)
            .unwrap();
        assert!(matches!(
            s.try_resize(p, Rect::from_corners(0, 0, 15, 15), None),
            Err(ClaimError::OutsideParent)
        ));
        let pc = s.claims.get(&p).unwrap();
        assert_eq!((pc.min_x, pc.min_z, pc.max_x, pc.max_z), (0, 0, 20, 20));
        s.try_resize(p, Rect::from_corners(0, 0, 30, 30), None)
            .unwrap();
        s.try_resize(p, Rect::from_corners(5, 5, 20, 20), None)
            .unwrap();
    }

    #[test]
    fn child_resize_respects_parent_and_siblings_without_minimum() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 30, 30),
                0,
                None,
            )
            .unwrap();
        let c1 = s
            .try_create_child(p, Rect::from_corners(0, 0, 5, 5), 0)
            .unwrap();
        s.try_create_child(p, Rect::from_corners(20, 20, 25, 25), 0)
            .unwrap();
        s.try_resize(c1, Rect::from_corners(0, 0, 0, 0), None)
            .unwrap();
        let child = s.claims.get(&c1).unwrap();
        assert_eq!(
            (child.min_x, child.min_z, child.max_x, child.max_z),
            (0, 0, 0, 0)
        );
        assert!(matches!(
            s.try_resize(c1, Rect::from_corners(0, 0, 40, 5), None),
            Err(ClaimError::OutsideParent)
        ));
        assert!(matches!(
            s.try_resize(c1, Rect::from_corners(0, 0, 25, 25), None),
            Err(ClaimError::Overlaps { .. })
        ));
    }

    #[test]
    fn child_claims_do_not_count_against_player_claim_limit() {
        let mut s = ClaimStore::default();
        for i in 0..MAX_CLAIMS_PER_PLAYER as i32 {
            let base = i * 20;
            s.try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(base, 0, base + 9, 9),
                0,
                None,
            )
            .unwrap();
        }
        let first = s.top_level_claims_of("u1")[0].id;
        assert!(
            s.try_create_child(first, Rect::from_corners(1, 1, 5, 5), 0)
                .is_ok()
        );
        let base = MAX_CLAIMS_PER_PLAYER as i32 * 20;
        assert!(matches!(
            s.try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(base, 0, base + 9, 9),
                0,
                None
            ),
            Err(ClaimError::TooMany { .. })
        ));
    }

    #[test]
    fn top_level_claims_of_excludes_children() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        s.try_create_child(p, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        s.try_create_child(p, Rect::from_corners(6, 6, 9, 9), 0)
            .unwrap();
        assert_eq!(s.claims_of("u1").len(), 3);
        assert_eq!(s.top_level_claims_of("u1").len(), 1);
        assert_eq!(s.children_of(p).len(), 2);
    }

    #[test]
    fn claim_deserializes_without_subdivision_fields() {
        let json = r#"{
            "id": 0, "world": "w",
            "min_x": 0, "min_z": 0, "max_x": 9, "max_z": 9,
            "owner": "u1", "owner_name": "Alice"
        }"#;
        let c: Claim = serde_json::from_str(json).unwrap();
        assert_eq!(c.parent_id, None);
        assert!(!c.inherit_nothing);
        assert!(!c.explosions_allowed);
        let child = Claim {
            parent_id: Some(3),
            inherit_nothing: true,
            explosions_allowed: true,
            ..c.clone()
        };
        let round: Claim = serde_json::from_str(&serde_json::to_string(&child).unwrap()).unwrap();
        assert_eq!(round.parent_id, Some(3));
        assert!(round.inherit_nothing);
        assert!(round.explosions_allowed);
    }

    #[test]
    fn explosions_allowed_resolves_from_top_level_claim() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(5, 5, 10, 10), 0)
            .unwrap();
        assert!(!s.explosions_allowed_for(s.claims.get(&p).unwrap()));
        assert!(!s.explosions_allowed_for(s.claims.get(&c).unwrap()));
        s.claims.get_mut(&p).unwrap().explosions_allowed = true;
        assert!(s.explosions_allowed_for(s.claims.get(&p).unwrap()));
        assert!(s.explosions_allowed_for(s.claims.get(&c).unwrap()));
        let mut lone = claim("w", 100, 100, 110, 110);
        assert!(!s.explosions_allowed_for(&lone));
        lone.explosions_allowed = true;
        assert!(s.explosions_allowed_for(&lone));
    }

    #[test]
    fn explosion_proof_is_decided_per_column() {
        let mut s = ClaimStore::default();
        let open = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 19, 19),
                0,
                None,
            )
            .unwrap();
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(20, 0, 39, 19),
            0,
            None,
        )
        .unwrap();
        s.claims.get_mut(&open).unwrap().explosions_allowed = true;
        assert!(!s.explosion_proof("w", 19, 5));
        assert!(s.explosion_proof("w", 20, 5));
        assert!(!s.explosion_proof("w", 40, 5));
        assert!(!s.explosion_proof("nether", 20, 5));
    }

    #[test]
    fn store_effective_trust_mirrors_allows_inheritance() {
        let mut s = ClaimStore::default();
        let p = s
            .try_create(
                "w".into(),
                "owner".into(),
                "O".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let c = s
            .try_create_child(p, Rect::from_corners(2, 2, 6, 6), 0)
            .unwrap();
        s.claims
            .get_mut(&p)
            .unwrap()
            .trusts
            .insert("friend".into(), TrustLevel::Build);
        let child = s.claims.get(&c).unwrap().clone();
        assert_eq!(s.effective_trust(&child, "friend"), Some(TrustLevel::Build));
        assert_eq!(s.effective_trust(&child, "owner"), Some(TrustLevel::Manage));
        assert_eq!(s.effective_trust(&child, "stranger"), None);
        s.claims.get_mut(&c).unwrap().inherit_nothing = true;
        s.claims
            .get_mut(&c)
            .unwrap()
            .trusts
            .insert("tenant".into(), TrustLevel::Container);
        let child = s.claims.get(&c).unwrap().clone();
        assert_eq!(s.effective_trust(&child, "friend"), None);
        assert_eq!(
            s.effective_trust(&child, "tenant"),
            Some(TrustLevel::Container)
        );
    }
    #[test]
    fn claim_within_respects_radius_and_opt_in() {
        let mut s = ClaimStore::default();
        let id = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 19, 19),
                0,
                None,
            )
            .unwrap();
        assert!(s.claim_within("w", 10, 10, 8).is_some());
        assert!(s.claim_within("w", 20, 10, 8).is_some());
        assert!(s.claim_within("w", 27, 10, 8).is_some());
        assert!(s.claim_within("w", 28, 10, 8).is_none());
        assert!(s.claim_within("w", 20, 10, 0).is_none());
        assert!(s.claim_within("w", 19, 10, 0).is_some());
        assert!(s.claim_within("nether", 10, 10, 8).is_none());
        s.claims.get_mut(&id).unwrap().explosions_allowed = true;
        let near = s.claim_within("w", 25, 10, 8);
        assert!(near.is_some_and(|c| s.explosions_allowed_for(c)));
    }

    #[test]
    fn liquid_blocked_only_when_entering_from_foreign_land() {
        let mut s = ClaimStore::default();
        let mut claim = |owner: &str, x1, x2| {
            s.try_create(
                "w".into(),
                owner.into(),
                "N".into(),
                Rect::from_corners(x1, 0, x2, 19),
                0,
                None,
            )
            .unwrap()
        };
        let a = claim("u1", 0, 19);
        claim("u1", 20, 39);
        claim("u2", 40, 59);
        s.try_create_child(a, Rect::from_corners(0, 0, 9, 9), 0)
            .unwrap();
        assert!(s.liquid_blocked("w", 0, 15, &[(-1, 15)]));
        assert!(s.liquid_blocked("w", 0, 5, &[(-1, 5)]));
        assert!(!s.liquid_blocked("w", 5, 15, &[(4, 15)]));
        assert!(!s.liquid_blocked("w", 9, 5, &[(10, 5)]));
        assert!(!s.liquid_blocked("w", -1, 5, &[(0, 5)]));
        assert!(!s.liquid_blocked("w", 20, 5, &[(19, 5)]));
        assert!(s.liquid_blocked("w", 40, 5, &[(39, 5)]));
        assert!(!s.liquid_blocked("w", 0, 15, &[(-1, 15), (1, 15)]));
        assert!(!s.liquid_blocked("nether", 0, 15, &[(-1, 15)]));
    }

    #[test]
    fn claim_within_prefers_a_protected_claim() {
        let mut s = ClaimStore::default();
        let open = s
            .try_create(
                "w".into(),
                "u1".into(),
                "A".into(),
                Rect::from_corners(0, 0, 19, 19),
                0,
                None,
            )
            .unwrap();
        s.claims.get_mut(&open).unwrap().explosions_allowed = true;
        s.try_create(
            "w".into(),
            "u2".into(),
            "B".into(),
            Rect::from_corners(30, 0, 49, 19),
            0,
            None,
        )
        .unwrap();
        let hit = s.claim_within("w", 25, 10, 8).unwrap();
        assert!(!s.explosions_allowed_for(hit));
        assert_eq!(hit.owner, "u2");
    }

    fn store_with_plot() -> (ClaimStore, ClaimId, ClaimId) {
        let mut s = ClaimStore::default();
        let rect = Rect::from_corners(0, 0, 19, 9);
        let id = s
            .try_create("w".into(), "alice".into(), "Alice".into(), rect, 0, None)
            .unwrap();
        let plot = s
            .try_create_child(id, Rect::from_corners(2, 2, 7, 7), 0)
            .unwrap();
        for claim in [id, plot] {
            let trusts = &mut s.claims.get_mut(&claim).unwrap().trusts;
            trusts.insert("friend".into(), TrustLevel::Manage);
        }
        (s, id, plot)
    }

    #[test]
    fn transfer_moves_plots_and_clears_trust() {
        let (mut s, id, plot) = store_with_plot();
        s.transfer(id, "bob", "Bob", Some(200)).unwrap();
        for claim in [id, plot] {
            let claim = &s.claims[&claim];
            assert_eq!(
                (claim.owner.as_str(), claim.owner_name.as_str()),
                ("bob", "Bob")
            );
            assert!(claim.trusts.is_empty());
        }
    }

    #[test]
    fn transfer_over_the_budget_changes_nothing() {
        let (mut s, id, _) = store_with_plot();
        assert_eq!(
            s.transfer(id, "bob", "Bob", Some(199)),
            Err(ClaimError::InsufficientBlocks {
                needed: 200,
                available: 199
            })
        );
        assert_eq!(s.claims[&id].owner, "alice");
        assert!(!s.claims[&id].trusts.is_empty());
    }

    #[test]
    fn transfer_over_the_claim_limit_is_refused() {
        let (mut s, id, _) = store_with_plot();
        for i in 0..MAX_CLAIMS_PER_PLAYER as i32 {
            let rect = Rect::from_corners(100 * (i + 1), 0, 100 * (i + 1) + 9, 9);
            s.try_create("w".into(), "bob".into(), "Bob".into(), rect, 0, None)
                .unwrap();
        }
        assert_eq!(
            s.transfer(id, "bob", "Bob", None),
            Err(ClaimError::TooMany {
                limit: MAX_CLAIMS_PER_PLAYER
            })
        );
        assert_eq!(s.claims[&id].owner, "alice");
    }
}
