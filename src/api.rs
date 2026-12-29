use std::collections::HashSet;

use landclaim_proto::{
    AddBlocks, Blocks, CanAct, CanActResult, Claim, ClaimAt, ClaimAtResult, ClaimList, CreateClaim,
    CreateSubdivision, DeleteClaim, DeleteResult, Error, ErrorCode, GetBlocks, GetClaim,
    ListClaims, Message, Request, Response, SPEC_VERSION, SetBlocks, TakeBlocks, Trust, TrustLevel,
    request, response, trust, uuid_bytes, uuid_string,
};

use crate::config::Config;
use crate::economy::PlayerStore;
use crate::model::{self, ClaimError, ClaimStore, Rect};

const MAX_REASON: usize = 200;
const MAX_OWNER_NAME: usize = 64;
const DEFAULT_LIST_LIMIT: usize = 100;
const MAX_LIST_LIMIT: u32 = 1000;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Effects {
    pub claims_changed: bool,
    pub players_changed: bool,
    pub audit: Option<String>,
}

pub struct Stores<'a> {
    pub claims: &'a mut ClaimStore,
    pub players: &'a mut PlayerStore,
    pub cfg: &'a Config,
    pub admin_ignore: &'a HashSet<String>,
}

impl Stores<'_> {
    fn accrued_or_initial(&self, uuid: &str) -> i64 {
        self.players
            .players
            .get(uuid)
            .map_or(i64::from(self.cfg.initial_claim_blocks), |p| {
                p.accrued_blocks
            })
    }

    fn available_or_initial(&self, uuid: &str) -> i64 {
        self.accrued_or_initial(uuid)
            .saturating_sub(self.claims.used_blocks(uuid))
    }

    fn blocks(&self, uuid: &str) -> Blocks {
        let accrued = self.players.accrued_blocks(uuid);
        let used = self.claims.used_blocks(uuid);
        Blocks {
            accrued,
            used,
            remaining: accrued.saturating_sub(used),
        }
    }
}

type Outcome = Result<(response::Body, Effects), Error>;

#[must_use]
pub fn handle(
    stores: &mut Stores<'_>,
    sender: &str,
    request: &[u8],
    now: u64,
) -> (Vec<u8>, Effects) {
    let (body, effects) = execute(stores, sender, request, now)
        .unwrap_or_else(|error| (response::Body::Error(error), Effects::default()));
    (Response::new(body).encode_to_vec(), effects)
}

fn execute(stores: &mut Stores<'_>, sender: &str, request: &[u8], now: u64) -> Outcome {
    let request = Request::decode(request)
        .map_err(|_| Error::new(ErrorCode::Malformed, "not a valid Request message"))?;
    let version = request
        .version
        .ok_or_else(|| Error::new(ErrorCode::Malformed, "request is missing its version"))?;
    if !SPEC_VERSION.is_compatible_with(&version) {
        return Err(Error::new(
            ErrorCode::VersionMismatch,
            format!("server speaks {SPEC_VERSION}, caller speaks {version}"),
        ));
    }
    let body = request
        .body
        .ok_or_else(|| Error::new(ErrorCode::UnknownRequest, "request has no recognised body"))?;
    match body {
        request::Body::GetBlocks(m) => read(get_blocks(stores, &m)),
        request::Body::GetClaim(m) => read(get_claim(stores, &m)),
        request::Body::ClaimAt(m) => read(claim_at(stores, &m)),
        request::Body::ListClaims(m) => read(list_claims(stores, &m)),
        request::Body::CanAct(m) => read(can_act(stores, &m)),
        request::Body::AddBlocks(m) => add_blocks(stores, sender, &m),
        request::Body::TakeBlocks(m) => take_blocks(stores, sender, &m),
        request::Body::SetBlocks(m) => set_blocks(stores, sender, &m),
        request::Body::CreateClaim(m) => create_claim(stores, sender, &m, now),
        request::Body::CreateSubdivision(m) => create_subdivision(stores, sender, &m, now),
        request::Body::DeleteClaim(m) => delete_claim(stores, sender, &m),
    }
}

fn read(result: Result<response::Body, Error>) -> Outcome {
    result.map(|body| (body, Effects::default()))
}

fn get_blocks(stores: &Stores<'_>, m: &GetBlocks) -> Result<response::Body, Error> {
    let uuid = parse_player(&m.player)?;
    Ok(response::Body::Blocks(stores.blocks(&uuid)))
}

fn get_claim(stores: &Stores<'_>, m: &GetClaim) -> Result<response::Body, Error> {
    let claim = find_claim(stores, m.id)?;
    Ok(response::Body::Claim(to_proto_claim(stores.claims, claim)))
}

fn claim_at(stores: &Stores<'_>, m: &ClaimAt) -> Result<response::Body, Error> {
    require_world(&m.world)?;
    let claim = stores
        .claims
        .claim_at(&m.world, m.x, m.z)
        .map(|c| to_proto_claim(stores.claims, c));
    Ok(response::Body::ClaimAt(ClaimAtResult { claim }))
}

fn list_claims(stores: &Stores<'_>, m: &ListClaims) -> Result<response::Body, Error> {
    let owner = if m.owner.is_empty() {
        None
    } else {
        let owner = uuid_string(&m.owner)
            .ok_or_else(|| invalid("owner must be empty or a 16-byte UUID"))?;
        Some(owner)
    };
    let limit = match m.limit {
        0 => DEFAULT_LIST_LIMIT,
        n if n > MAX_LIST_LIMIT => {
            return Err(invalid(format!("limit must be {MAX_LIST_LIMIT} or less")));
        }
        n => n as usize,
    };
    let mut matches: Vec<_> = stores
        .claims
        .claims
        .values()
        .filter(|c| owner.as_deref().is_none_or(|o| c.owner == o))
        .filter(|c| m.after_id.is_none_or(|id| c.id > id))
        .collect();
    matches.sort_by_key(|c| c.id);
    let more = matches.len() > limit;
    let claims = matches
        .into_iter()
        .take(limit)
        .map(|c| to_proto_claim(stores.claims, c))
        .collect();
    Ok(response::Body::Claims(ClaimList { claims, more }))
}

fn can_act(stores: &Stores<'_>, m: &CanAct) -> Result<response::Body, Error> {
    let level = level_from_proto(m.level)
        .ok_or_else(|| invalid("level must be a specified trust level"))?;
    require_world(&m.world)?;
    let uuid = parse_player(&m.player)?;
    let claim = stores.claims.claim_at(&m.world, m.x, m.z);
    let allowed = claim.is_none_or(|c| {
        stores.admin_ignore.contains(&uuid) || stores.claims.allows(c, &uuid, level)
    });
    Ok(response::Body::CanAct(CanActResult {
        allowed,
        claim_id: claim.map(|c| c.id),
    }))
}

fn add_blocks(stores: &mut Stores<'_>, sender: &str, m: &AddBlocks) -> Outcome {
    let uuid = parse_player(&m.player)?;
    require_positive(m.amount)?;
    let accrued = stores
        .accrued_or_initial(&uuid)
        .checked_add(m.amount)
        .ok_or_else(|| invalid("amount too large"))?;
    let audit = format!(
        "{sender} add_blocks {uuid} +{} (accrued {accrued})",
        m.amount
    );
    Ok(store_blocks(stores, &uuid, accrued, audit, &m.reason))
}

fn take_blocks(stores: &mut Stores<'_>, sender: &str, m: &TakeBlocks) -> Outcome {
    let uuid = parse_player(&m.player)?;
    require_positive(m.amount)?;
    let available = stores.available_or_initial(&uuid);
    if available < m.amount {
        return Err(Error {
            code: ErrorCode::InsufficientBlocks as i32,
            message: format!("needs {}, {available} available", m.amount),
            available,
        });
    }
    let accrued = stores.accrued_or_initial(&uuid).saturating_sub(m.amount);
    let audit = format!(
        "{sender} take_blocks {uuid} -{} (accrued {accrued})",
        m.amount
    );
    Ok(store_blocks(stores, &uuid, accrued, audit, &m.reason))
}

fn set_blocks(stores: &mut Stores<'_>, sender: &str, m: &SetBlocks) -> Outcome {
    let uuid = parse_player(&m.player)?;
    if m.accrued < 0 {
        return Err(invalid("accrued must be >= 0"));
    }
    let audit = format!("{sender} set_blocks {uuid} accrued={}", m.accrued);
    Ok(store_blocks(stores, &uuid, m.accrued, audit, &m.reason))
}

fn store_blocks(
    stores: &mut Stores<'_>,
    uuid: &str,
    accrued: i64,
    mut audit: String,
    reason: &str,
) -> (response::Body, Effects) {
    stores.players.ensure(uuid, stores.cfg);
    let player = stores.players.players.get_mut(uuid).expect("ensured above");
    player.accrued_blocks = accrued;

    let reason = clean(reason, MAX_REASON);
    if !reason.is_empty() {
        audit = format!("{audit} — {reason}");
    }
    let effects = Effects {
        players_changed: true,
        ..audited(audit)
    };
    (response::Body::Blocks(stores.blocks(uuid)), effects)
}

fn create_claim(stores: &mut Stores<'_>, sender: &str, m: &CreateClaim, now: u64) -> Outcome {
    let owner = parse_player(&m.owner)?;
    require_world(&m.world)?;
    let owner_name = if m.owner_name.is_empty() {
        known_name(stores, &owner)
    } else {
        clean(&m.owner_name, MAX_OWNER_NAME)
    };
    let budget = (!m.free).then(|| stores.available_or_initial(&owner));
    let rect = Rect::from_corners(m.x1, m.z1, m.x2, m.z2);
    let id = stores
        .claims
        .try_create(
            m.world.clone(),
            owner.clone(),
            owner_name,
            rect,
            now,
            budget,
        )
        .map_err(claim_error)?;

    let players_changed = stores.players.ensure(&owner, stores.cfg);
    let free = if m.free { ", free" } else { "" };
    let audit = format!(
        "{sender} create_claim #{id} for {owner} ({} blocks{free})",
        rect.area()
    );
    let effects = Effects {
        claims_changed: true,
        players_changed,
        ..audited(audit)
    };
    Ok((created_claim(stores, id), effects))
}

fn create_subdivision(
    stores: &mut Stores<'_>,
    sender: &str,
    m: &CreateSubdivision,
    now: u64,
) -> Outcome {
    let rect = Rect::from_corners(m.x1, m.z1, m.x2, m.z2);
    let id = stores
        .claims
        .try_create_child(m.parent_id, rect, now)
        .map_err(claim_error)?;
    let owner = &stores.claims.claims[&id].owner;
    let audit = format!(
        "{sender} create_subdivision #{id} in #{} for {owner}",
        m.parent_id
    );
    let effects = Effects {
        claims_changed: true,
        ..audited(audit)
    };
    Ok((created_claim(stores, id), effects))
}

fn delete_claim(stores: &mut Stores<'_>, sender: &str, m: &DeleteClaim) -> Outcome {
    find_claim(stores, m.id)?;
    let children = stores.claims.children_of(m.id);
    let mut audit = format!("{sender} delete_claim #{}", m.id);
    if !children.is_empty() {
        audit = format!("{audit} (+{} subdivisions)", children.len());
    }
    let deleted = std::iter::once(m.id)
        .chain(children.iter().map(|c| c.id))
        .collect();
    stores.claims.remove(m.id);
    let effects = Effects {
        claims_changed: true,
        ..audited(audit)
    };
    Ok((response::Body::Deleted(DeleteResult { deleted }), effects))
}

fn audited(action: String) -> Effects {
    Effects {
        audit: Some(format!("landclaim API: {action}")),
        ..Effects::default()
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorCode::InvalidArgument, message)
}

fn parse_player(bytes: &[u8]) -> Result<String, Error> {
    uuid_string(bytes).ok_or_else(|| invalid("player must be a 16-byte UUID"))
}

fn require_world(world: &str) -> Result<(), Error> {
    if world.is_empty() {
        return Err(invalid("world must not be empty"));
    }
    Ok(())
}

fn require_positive(amount: i64) -> Result<(), Error> {
    if amount <= 0 {
        return Err(invalid("amount must be positive"));
    }
    Ok(())
}

fn find_claim<'a>(stores: &'a Stores<'_>, id: u64) -> Result<&'a model::Claim, Error> {
    stores
        .claims
        .claims
        .get(&id)
        .ok_or_else(|| Error::new(ErrorCode::NotFound, format!("no claim with id {id}")))
}

fn created_claim(stores: &Stores<'_>, id: u64) -> response::Body {
    response::Body::Claim(to_proto_claim(stores.claims, &stores.claims.claims[&id]))
}

fn known_name(stores: &Stores<'_>, uuid: &str) -> String {
    stores
        .players
        .players
        .get(uuid)
        .map(|p| p.name.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn clean(s: &str, max_chars: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

fn to_proto_claim(store: &ClaimStore, claim: &model::Claim) -> Claim {
    let mut entries: Vec<_> = claim.trusts.iter().collect();
    entries.sort_by_key(|(subject, _)| *subject);
    let trusts = entries
        .into_iter()
        .filter_map(|(subject, level)| to_proto_trust(subject, *level))
        .collect();
    Claim {
        id: claim.id,
        world: claim.world.clone(),
        min_x: claim.min_x,
        min_z: claim.min_z,
        max_x: claim.max_x,
        max_z: claim.max_z,
        owner: uuid_bytes(&claim.owner).map(Vec::from).unwrap_or_default(),
        owner_name: claim.owner_name.clone(),
        parent_id: claim.parent_id,
        explosions_allowed: store.explosions_allowed_for(claim),
        inherit_nothing: claim.inherit_nothing,
        trusts,
        created_at: claim.created_at_epoch_s,
    }
}

fn to_proto_trust(subject: &str, level: model::TrustLevel) -> Option<Trust> {
    let subject = if subject == "public" {
        trust::Subject::Everyone(true)
    } else {
        trust::Subject::Player(uuid_bytes(subject)?.to_vec())
    };
    Some(Trust {
        subject: Some(subject),
        level: level_to_proto(level) as i32,
    })
}

fn level_to_proto(level: model::TrustLevel) -> TrustLevel {
    match level {
        model::TrustLevel::Access => TrustLevel::Access,
        model::TrustLevel::Container => TrustLevel::Container,
        model::TrustLevel::Build => TrustLevel::Build,
        model::TrustLevel::Manage => TrustLevel::Manage,
    }
}

fn level_from_proto(level: i32) -> Option<model::TrustLevel> {
    match TrustLevel::try_from(level).ok()? {
        TrustLevel::Access => Some(model::TrustLevel::Access),
        TrustLevel::Container => Some(model::TrustLevel::Container),
        TrustLevel::Build => Some(model::TrustLevel::Build),
        TrustLevel::Manage => Some(model::TrustLevel::Manage),
        TrustLevel::Unspecified => None,
    }
}

fn claim_error(e: ClaimError) -> Error {
    match e {
        ClaimError::TooSmall { width, length } => Error::new(
            ErrorCode::TooSmall,
            format!("area too small ({width}x{length})"),
        ),
        ClaimError::TooBig { width, length } => Error::new(
            ErrorCode::TooBig,
            format!("area too large ({width}x{length})"),
        ),
        ClaimError::Overlaps { other_owner } => Error::new(
            ErrorCode::Overlaps,
            format!("overlaps a claim owned by {other_owner}"),
        ),
        ClaimError::TooMany { limit } => Error::new(
            ErrorCode::TooManyClaims,
            format!("claim limit reached ({limit})"),
        ),
        ClaimError::NotFound => Error::new(ErrorCode::NotFound, "claim or parent does not exist"),
        ClaimError::InsufficientBlocks { needed, available } => Error {
            code: ErrorCode::InsufficientBlocks as i32,
            message: format!("needs {needed} claim blocks, {available} available"),
            available,
        },
        ClaimError::OutsideParent => Error::new(
            ErrorCode::OutsideParent,
            "subdivision must stay within its parent",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVERWORLD: &str = "minecraft:overworld";

    fn pbytes(b: u8) -> Vec<u8> {
        vec![b; 16]
    }
    fn pstr(b: u8) -> String {
        uuid_string(&[b; 16]).unwrap()
    }

    fn run(
        claims: &mut ClaimStore,
        players: &mut PlayerStore,
        cfg: &Config,
        admin: &HashSet<String>,
        body: request::Body,
    ) -> (Response, Effects) {
        let mut stores = Stores {
            claims,
            players,
            cfg,
            admin_ignore: admin,
        };
        let bytes = Request::new(body).encode_to_vec();
        let (out, eff) = handle(&mut stores, "shop", &bytes, 1_000);
        (Response::decode(out.as_slice()).unwrap(), eff)
    }

    fn error_of(r: &Response) -> ErrorCode {
        match &r.body {
            Some(response::Body::Error(e)) => ErrorCode::try_from(e.code).unwrap(),
            other => panic!("expected an error, got {other:?}"),
        }
    }

    fn blocks_of(r: &Response) -> Blocks {
        match &r.body {
            Some(response::Body::Blocks(b)) => *b,
            other => panic!("expected blocks, got {other:?}"),
        }
    }

    fn empty() -> (ClaimStore, PlayerStore, Config, HashSet<String>) {
        (
            ClaimStore::default(),
            PlayerStore::default(),
            Config::default(),
            HashSet::new(),
        )
    }

    #[test]
    fn garbage_bytes_never_panic_and_report_malformed() {
        let (mut c, mut p, cfg, a) = empty();
        for bytes in [
            vec![0xff, 0xff, 0xff, 0xff],
            vec![0x08],
            vec![],
            b"not protobuf at all".to_vec(),
        ] {
            let mut stores = Stores {
                claims: &mut c,
                players: &mut p,
                cfg: &cfg,
                admin_ignore: &a,
            };
            let (out, eff) = handle(&mut stores, "x", &bytes, 0);
            let resp = Response::decode(out.as_slice()).unwrap();
            assert_eq!(resp.version, Some(SPEC_VERSION));
            assert!(matches!(resp.body, Some(response::Body::Error(_))));
            assert_eq!(eff, Effects::default());
        }
    }

    #[test]
    fn missing_version_is_malformed() {
        let (mut c, mut p, cfg, a) = empty();
        let req = Request {
            version: None,
            body: Some(request::Body::GetBlocks(GetBlocks { player: pbytes(1) })),
        };
        let mut stores = Stores {
            claims: &mut c,
            players: &mut p,
            cfg: &cfg,
            admin_ignore: &a,
        };
        let (out, _) = handle(&mut stores, "x", &req.encode_to_vec(), 0);
        assert_eq!(
            error_of(&Response::decode(out.as_slice()).unwrap()),
            ErrorCode::Malformed
        );
    }

    #[test]
    fn different_major_is_version_mismatch_but_minor_is_served() {
        let (mut c, mut p, cfg, a) = empty();
        let mk = |major, minor| Request {
            version: Some(landclaim_proto::Version {
                major,
                minor,
                patch: 0,
            }),
            body: Some(request::Body::GetBlocks(GetBlocks { player: pbytes(1) })),
        };
        let mut stores = Stores {
            claims: &mut c,
            players: &mut p,
            cfg: &cfg,
            admin_ignore: &a,
        };
        let (out, _) = handle(
            &mut stores,
            "x",
            &mk(SPEC_VERSION.major + 1, 0).encode_to_vec(),
            0,
        );
        assert_eq!(
            error_of(&Response::decode(out.as_slice()).unwrap()),
            ErrorCode::VersionMismatch
        );
        let (out, _) = handle(
            &mut stores,
            "x",
            &mk(SPEC_VERSION.major, 99).encode_to_vec(),
            0,
        );
        assert!(matches!(
            Response::decode(out.as_slice()).unwrap().body,
            Some(response::Body::Blocks(_))
        ));
    }

    #[test]
    fn empty_body_is_unknown_request() {
        let (mut c, mut p, cfg, a) = empty();
        let req = Request {
            version: Some(SPEC_VERSION),
            body: None,
        };
        let mut stores = Stores {
            claims: &mut c,
            players: &mut p,
            cfg: &cfg,
            admin_ignore: &a,
        };
        let (out, _) = handle(&mut stores, "x", &req.encode_to_vec(), 0);
        assert_eq!(
            error_of(&Response::decode(out.as_slice()).unwrap()),
            ErrorCode::UnknownRequest
        );
    }

    #[test]
    fn every_response_carries_the_spec_version() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::GetBlocks(GetBlocks { player: pbytes(1) }),
        );
        assert_eq!(resp.version, Some(SPEC_VERSION));
    }

    #[test]
    fn get_blocks_reads_without_creating_a_record() {
        let (mut c, mut p, cfg, a) = empty();
        c.try_create(
            OVERWORLD.into(),
            pstr(1),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::GetBlocks(GetBlocks { player: pbytes(1) }),
        );
        let b = blocks_of(&resp);
        assert_eq!((b.accrued, b.used, b.remaining), (0, 100, -100));
        assert!(p.players.is_empty());
        assert_eq!(eff, Effects::default());
    }

    #[test]
    fn add_blocks_creates_record_grants_and_audits() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::AddBlocks(AddBlocks {
                player: pbytes(0xaa),
                amount: 100,
                reason: "welcome".into(),
            }),
        );
        assert_eq!(blocks_of(&resp).accrued, 300);
        assert!(eff.players_changed);
        assert!(!eff.claims_changed);
        assert_eq!(
            eff.audit.unwrap(),
            format!(
                "landclaim API: shop add_blocks {} +100 (accrued 300) — welcome",
                pstr(0xaa)
            )
        );
    }

    #[test]
    fn add_blocks_rejects_non_positive() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::AddBlocks(AddBlocks {
                player: pbytes(1),
                amount: 0,
                reason: String::new(),
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
        assert_eq!(eff, Effects::default());
    }

    #[test]
    fn add_blocks_rejects_overflow_and_changes_nothing() {
        let (mut c, mut p, cfg, a) = empty();
        p.touch(&pstr(1), "A", 5, &cfg);
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::AddBlocks(AddBlocks {
                player: pbytes(1),
                amount: i64::MAX,
                reason: String::new(),
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
        assert_eq!(eff, Effects::default());
        assert_eq!(p.players[&pstr(1)].accrued_blocks, 200);
    }

    #[test]
    fn extreme_values_never_panic() {
        let (mut c, mut p, cfg, a) = empty();
        let bodies = [
            request::Body::AddBlocks(AddBlocks {
                player: pbytes(1),
                amount: i64::MAX,
                reason: "x".into(),
            }),
            request::Body::TakeBlocks(TakeBlocks {
                player: pbytes(1),
                amount: i64::MAX,
                reason: "x".into(),
            }),
            request::Body::SetBlocks(SetBlocks {
                player: pbytes(1),
                accrued: i64::MAX,
                reason: "x".into(),
            }),
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: "x".into(),
                world: OVERWORLD.into(),
                x1: i32::MIN,
                z1: i32::MIN,
                x2: i32::MAX,
                z2: i32::MAX,
                free: false,
            }),
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: "x".into(),
                world: OVERWORLD.into(),
                x1: i32::MIN,
                z1: i32::MIN,
                x2: i32::MAX,
                z2: i32::MAX,
                free: true,
            }),
            request::Body::CreateSubdivision(CreateSubdivision {
                parent_id: u64::MAX,
                x1: i32::MIN,
                z1: i32::MIN,
                x2: i32::MAX,
                z2: i32::MAX,
            }),
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: Some(u64::MAX),
                limit: 1000,
            }),
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: None,
                limit: u32::MAX,
            }),
            request::Body::CanAct(CanAct {
                player: pbytes(1),
                world: OVERWORLD.into(),
                x: i32::MIN,
                z: i32::MAX,
                level: TrustLevel::Manage as i32,
            }),
            request::Body::ClaimAt(ClaimAt {
                world: OVERWORLD.into(),
                x: i32::MIN,
                z: i32::MAX,
            }),
            request::Body::GetClaim(GetClaim { id: u64::MAX }),
        ];
        for body in bodies {
            let (resp, _) = run(&mut c, &mut p, &cfg, &a, body);
            assert_eq!(resp.version, Some(SPEC_VERSION));
            assert!(resp.body.is_some());
        }
    }

    #[test]
    fn take_blocks_charges_when_sufficient() {
        let (mut c, mut p, cfg, a) = empty();
        p.touch(&pstr(1), "A", 500, &cfg);
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::TakeBlocks(TakeBlocks {
                player: pbytes(1),
                amount: 50,
                reason: "rent".into(),
            }),
        );
        assert_eq!(blocks_of(&resp).accrued, 150);
        assert!(eff.players_changed);
        assert_eq!(p.players[&pstr(1)].last_seen_epoch_s, 500);
    }

    #[test]
    fn take_blocks_insufficient_leaves_state_untouched() {
        let (mut c, mut p, cfg, a) = empty();
        c.try_create(
            OVERWORLD.into(),
            pstr(1),
            "A".into(),
            Rect::from_corners(0, 0, 14, 14),
            0,
            None,
        )
        .unwrap();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::TakeBlocks(TakeBlocks {
                player: pbytes(1),
                amount: 10,
                reason: String::new(),
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InsufficientBlocks);
        match &resp.body {
            Some(response::Body::Error(e)) => assert_eq!(e.available, 200 - 225),
            _ => panic!(),
        }
        assert_eq!(eff, Effects::default());
        assert!(p.players.is_empty());
    }

    #[test]
    fn set_blocks_sets_accrued_and_rejects_negative() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::SetBlocks(SetBlocks {
                player: pbytes(1),
                accrued: 42,
                reason: String::new(),
            }),
        );
        assert_eq!(blocks_of(&resp).accrued, 42);
        assert!(eff.players_changed);
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::SetBlocks(SetBlocks {
                player: pbytes(1),
                accrued: -1,
                reason: String::new(),
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
        assert_eq!(eff, Effects::default());
    }

    #[test]
    fn get_claim_found_and_not_found() {
        let (mut c, mut p, cfg, a) = empty();
        let id = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "Alice".into(),
                Rect::from_corners(0, 0, 9, 9),
                7,
                None,
            )
            .unwrap();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::GetClaim(GetClaim { id }),
        );
        match resp.body {
            Some(response::Body::Claim(cl)) => {
                assert_eq!(cl.id, id);
                assert_eq!(cl.owner, pbytes(1));
                assert_eq!(cl.owner_name, "Alice");
                assert_eq!(cl.created_at, 7);
                assert_eq!(cl.parent_id, None);
            }
            other => panic!("{other:?}"),
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::GetClaim(GetClaim { id: 999 }),
        );
        assert_eq!(error_of(&resp), ErrorCode::NotFound);
    }

    #[test]
    fn claim_at_prefers_subdivision_and_reports_unclaimed() {
        let (mut c, mut p, cfg, a) = empty();
        let parent = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let child = c
            .try_create_child(parent, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ClaimAt(ClaimAt {
                world: OVERWORLD.into(),
                x: 2,
                z: 2,
            }),
        );
        match resp.body {
            Some(response::Body::ClaimAt(r)) => assert_eq!(r.claim.unwrap().id, child),
            other => panic!("{other:?}"),
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ClaimAt(ClaimAt {
                world: OVERWORLD.into(),
                x: 500,
                z: 500,
            }),
        );
        match resp.body {
            Some(response::Body::ClaimAt(r)) => assert!(r.claim.is_none()),
            other => panic!("{other:?}"),
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ClaimAt(ClaimAt {
                world: String::new(),
                x: 0,
                z: 0,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
    }

    fn claim_list(r: &Response) -> &ClaimList {
        match &r.body {
            Some(response::Body::Claims(l)) => l,
            other => panic!("expected a claim list, got {other:?}"),
        }
    }

    #[test]
    fn list_claims_paginates_and_filters_by_owner() {
        let (mut c, mut p, cfg, a) = empty();
        let id0 = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        let _sub = c
            .try_create_child(id0, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        c.try_create(
            OVERWORLD.into(),
            pstr(1),
            "A".into(),
            Rect::from_corners(100, 100, 109, 109),
            0,
            None,
        )
        .unwrap();
        c.try_create(
            OVERWORLD.into(),
            pstr(1),
            "A".into(),
            Rect::from_corners(200, 200, 209, 209),
            0,
            None,
        )
        .unwrap();
        c.try_create(
            OVERWORLD.into(),
            pstr(2),
            "B".into(),
            Rect::from_corners(300, 300, 309, 309),
            0,
            None,
        )
        .unwrap();

        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: pbytes(1),
                after_id: None,
                limit: 2,
            }),
        );
        let page = claim_list(&resp);
        assert_eq!(
            page.claims.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert!(page.more);
        assert_eq!(page.claims[1].parent_id, Some(id0));
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: pbytes(1),
                after_id: Some(1),
                limit: 2,
            }),
        );
        let page = claim_list(&resp);
        assert_eq!(
            page.claims.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![2, 3]
        );
        assert!(!page.more);

        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: None,
                limit: 0,
            }),
        );
        let page = claim_list(&resp);
        assert_eq!(
            page.claims.iter().map(|c| c.id).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4]
        );
        assert!(!page.more);

        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: Some(0),
                limit: 0,
            }),
        );
        assert_eq!(
            claim_list(&resp)
                .claims
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );

        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: None,
                limit: 1001,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: vec![1, 2, 3],
                after_id: None,
                limit: 0,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
    }

    #[test]
    fn list_claims_lists_the_first_claim() {
        let (mut c, mut p, cfg, a) = empty();
        let first = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        assert_eq!(first, 0);
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::ListClaims(ListClaims {
                owner: vec![],
                after_id: None,
                limit: 100,
            }),
        );
        let page = claim_list(&resp);
        assert_eq!(page.claims.len(), 1);
        assert_eq!(page.claims[0].id, 0);
    }

    #[test]
    fn can_act_matches_protection_decision() {
        let (mut c, mut p, cfg, mut a) = empty();
        let owner = pstr(1);
        c.try_create(
            OVERWORLD.into(),
            owner.clone(),
            "A".into(),
            Rect::from_corners(0, 0, 9, 9),
            0,
            None,
        )
        .unwrap();
        let build = TrustLevel::Build as i32;
        let at = |x, z, player| CanAct {
            player,
            world: OVERWORLD.into(),
            x,
            z,
            level: build,
        };

        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(at(500, 500, pbytes(2))),
        );
        match resp.body {
            Some(response::Body::CanAct(r)) => assert!(r.allowed && r.claim_id.is_none()),
            other => panic!("{other:?}"),
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(at(5, 5, pbytes(2))),
        );
        match resp.body {
            Some(response::Body::CanAct(r)) => assert!(!r.allowed && r.claim_id.is_some()),
            other => panic!("{other:?}"),
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(at(5, 5, pbytes(1))),
        );
        match resp.body {
            Some(response::Body::CanAct(r)) => assert!(r.allowed),
            _ => panic!(),
        }
        a.insert(pstr(2));
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(at(5, 5, pbytes(2))),
        );
        match resp.body {
            Some(response::Body::CanAct(r)) => assert!(r.allowed && r.claim_id.is_some()),
            _ => panic!(),
        }
    }

    #[test]
    fn can_act_honours_subdivision_inheritance() {
        let (mut c, mut p, cfg, a) = empty();
        let owner = pstr(1);
        let parent = c
            .try_create(
                OVERWORLD.into(),
                owner,
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let child = c
            .try_create_child(parent, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        c.claims
            .get_mut(&parent)
            .unwrap()
            .trusts
            .insert(pstr(2), model::TrustLevel::Build);
        let req = CanAct {
            player: pbytes(2),
            world: OVERWORLD.into(),
            x: 2,
            z: 2,
            level: TrustLevel::Build as i32,
        };
        let (resp, _) = run(&mut c, &mut p, &cfg, &a, request::Body::CanAct(req));
        match resp.body {
            Some(response::Body::CanAct(r)) => {
                assert!(r.allowed);
                assert_eq!(r.claim_id, Some(child));
            }
            _ => panic!(),
        }
    }

    #[test]
    fn can_act_rejects_unspecified_level_and_bad_uuid() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(CanAct {
                player: pbytes(1),
                world: OVERWORLD.into(),
                x: 0,
                z: 0,
                level: 0,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CanAct(CanAct {
                player: vec![1, 2, 3],
                world: OVERWORLD.into(),
                x: 0,
                z: 0,
                level: TrustLevel::Build as i32,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InvalidArgument);
    }

    #[test]
    fn create_claim_charges_budget_and_falls_back_owner_name() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: String::new(),
                world: OVERWORLD.into(),
                x1: 0,
                z1: 0,
                x2: 11,
                z2: 11,
                free: false,
            }),
        );
        let id = match resp.body {
            Some(response::Body::Claim(cl)) => {
                assert_eq!(cl.owner_name, "unknown");
                cl.id
            }
            other => panic!("{other:?}"),
        };
        assert!(eff.claims_changed && eff.players_changed);
        assert!(eff.audit.unwrap().contains(&format!("create_claim #{id}")));
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: String::new(),
                world: OVERWORLD.into(),
                x1: 100,
                z1: 100,
                x2: 109,
                z2: 109,
                free: false,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::InsufficientBlocks);
        assert_eq!(eff, Effects::default());
    }

    #[test]
    fn create_claim_free_bypasses_budget() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: "Zed".into(),
                world: OVERWORLD.into(),
                x1: 0,
                z1: 0,
                x2: 99,
                z2: 99,
                free: true,
            }),
        );
        assert!(matches!(resp.body, Some(response::Body::Claim(_))));
        assert!(eff.claims_changed);
        assert!(eff.audit.unwrap().contains(", free)"));
    }

    #[test]
    fn create_claim_maps_error_codes() {
        let (mut c, mut p, cfg, a) = empty();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: "A".into(),
                world: OVERWORLD.into(),
                x1: 0,
                z1: 0,
                x2: 0,
                z2: 0,
                free: true,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::TooSmall);
        c.try_create(
            OVERWORLD.into(),
            pstr(9),
            "X".into(),
            Rect::from_corners(0, 0, 20, 20),
            0,
            None,
        )
        .unwrap();
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(1),
                owner_name: "A".into(),
                world: OVERWORLD.into(),
                x1: 5,
                z1: 5,
                x2: 15,
                z2: 15,
                free: true,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::Overlaps);
    }

    #[test]
    fn create_subdivision_success_and_errors() {
        let (mut c, mut p, cfg, a) = empty();
        let parent = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateSubdivision(CreateSubdivision {
                parent_id: parent,
                x1: 1,
                z1: 1,
                x2: 5,
                z2: 5,
            }),
        );
        match resp.body {
            Some(response::Body::Claim(cl)) => assert_eq!(cl.parent_id, Some(parent)),
            other => panic!("{other:?}"),
        }
        assert!(eff.claims_changed);
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateSubdivision(CreateSubdivision {
                parent_id: parent,
                x1: 100,
                z1: 100,
                x2: 105,
                z2: 105,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::OutsideParent);
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateSubdivision(CreateSubdivision {
                parent_id: 999,
                x1: 1,
                z1: 1,
                x2: 5,
                z2: 5,
            }),
        );
        assert_eq!(error_of(&resp), ErrorCode::NotFound);
    }

    #[test]
    fn delete_claim_cascades_and_reports_deleted_ids() {
        let (mut c, mut p, cfg, a) = empty();
        let parent = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 20, 20),
                0,
                None,
            )
            .unwrap();
        let child1 = c
            .try_create_child(parent, Rect::from_corners(1, 1, 5, 5), 0)
            .unwrap();
        let child2 = c
            .try_create_child(parent, Rect::from_corners(6, 6, 9, 9), 0)
            .unwrap();
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::DeleteClaim(DeleteClaim { id: parent }),
        );
        match resp.body {
            Some(response::Body::Deleted(d)) => {
                assert_eq!(d.deleted, vec![parent, child1, child2]);
            }
            other => panic!("{other:?}"),
        }
        assert!(eff.claims_changed);
        assert!(eff.audit.unwrap().contains("+2 subdivisions"));
        assert!(c.claims.is_empty());
        let (resp, eff) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::DeleteClaim(DeleteClaim { id: parent }),
        );
        assert_eq!(error_of(&resp), ErrorCode::NotFound);
        assert_eq!(eff, Effects::default());
    }

    #[test]
    fn writes_do_not_touch_last_seen() {
        let (mut c, mut p, cfg, a) = empty();
        run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::AddBlocks(AddBlocks {
                player: pbytes(1),
                amount: 5,
                reason: String::new(),
            }),
        );
        run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::CreateClaim(CreateClaim {
                owner: pbytes(2),
                owner_name: "B".into(),
                world: OVERWORLD.into(),
                x1: 0,
                z1: 0,
                x2: 9,
                z2: 9,
                free: false,
            }),
        );
        assert_eq!(p.players[&pstr(1)].last_seen_epoch_s, 0);
        assert_eq!(p.players[&pstr(2)].last_seen_epoch_s, 0);
    }

    #[test]
    fn proto_claim_encodes_trusts_including_public() {
        let (mut c, mut p, cfg, a) = empty();
        let id = c
            .try_create(
                OVERWORLD.into(),
                pstr(1),
                "A".into(),
                Rect::from_corners(0, 0, 9, 9),
                0,
                None,
            )
            .unwrap();
        {
            let claim = c.claims.get_mut(&id).unwrap();
            claim.trusts.insert(pstr(2), model::TrustLevel::Container);
            claim
                .trusts
                .insert("public".into(), model::TrustLevel::Access);
        }
        let (resp, _) = run(
            &mut c,
            &mut p,
            &cfg,
            &a,
            request::Body::GetClaim(GetClaim { id }),
        );
        let cl = match resp.body {
            Some(response::Body::Claim(cl)) => cl,
            other => panic!("{other:?}"),
        };
        assert_eq!(cl.trusts.len(), 2);
        let everyone = cl
            .trusts
            .iter()
            .find(|t| matches!(t.subject, Some(trust::Subject::Everyone(true))))
            .unwrap();
        assert_eq!(everyone.level, TrustLevel::Access as i32);
        let player = cl
            .trusts
            .iter()
            .find(|t| matches!(&t.subject, Some(trust::Subject::Player(b)) if *b == pbytes(2)))
            .unwrap();
        assert_eq!(player.level, TrustLevel::Container as i32);
    }
}
