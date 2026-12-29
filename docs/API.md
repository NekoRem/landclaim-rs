# landclaim plugin api

other pumpkin plugins can read and change landclaim state over pumpkin's
plugin-to-plugin messaging (ipc). the api is **open to any plugin** — there is no
allowlist and no on/off switch; every successful write is audit-logged instead.

- **recipient:** the plugin named `landclaim`.
- **contract:** protocol buffers, defined in [message definitions](#message-definitions).
  you send an encoded `Request` and get back an encoded `Response`.
- **spec version:** `1.0.0` (independent of the landclaim plugin version).

## rust quick start

add the generated types crate. it depends only on `prost`, never on
`pumpkin-plugin-api`, so it does not duplicate the guest bindings:

```toml
[dependencies]
# Placeholder URL until the crate is published / has a public repo.
landclaim-proto = { git = "https://github.com/your-org/landclaim" }
```

build a request, send it, decode the reply:

```rust
use landclaim_proto::{request, response, GetBlocks, Message, Request, Response, SPEC_VERSION};
use pumpkin_plugin_api::ipc;

async fn get_blocks(player: [u8; 16]) -> Result<(), String> {
    // Every Request carries the spec version; `Request::new` stamps it for you.
    let req = Request::new(request::Body::GetBlocks(GetBlocks {
        player: player.to_vec(),
    }));

    // Three failure layers, from outermost to innermost:
    let sent =
        ipc::send_ipc_message(landclaim_proto::PLUGIN_NAME.to_string(), req.encode_to_vec()).await;
    let reply = match sent {
        // 1. Transport: LandClaim is not installed or not loaded.
        Err(()) => return Err("landclaim not available".into()),
        // 2. The recipient returned a transport error. LandClaim never does this
        //    (it always answers Ok with a typed Response), but handle it anyway.
        Ok(Err(msg)) => return Err(format!("rejected: {msg}")),
        Ok(Ok(bytes)) => bytes,
    };

    let resp = Response::decode(reply.as_slice()).map_err(|e| e.to_string())?;

    // Only the major version must match; a differing minor/patch is still served.
    if let Some(v) = resp.version {
        if !SPEC_VERSION.is_compatible_with(&v) {
            return Err(format!("landclaim speaks {v}"));
        }
    }

    // 3. A typed result — which may itself be an Error body.
    match resp.body {
        Some(response::Body::Blocks(b)) => {
            println!("remaining: {}", b.remaining);
            Ok(())
        }
        Some(response::Body::Error(e)) => Err(format!("api error {}: {}", e.code, e.message)),
        other => Err(format!("unexpected reply: {other:?}")),
    }
}
```

a player is a **16-byte big-endian uuid**. from a pumpkin `Uuid`:
`high.to_be_bytes()` followed by `low.to_be_bytes()`. `landclaim-proto` also
provides `uuid_string(&bytes)` / `uuid_bytes(&string)` to convert to and from the
lowercase, hyphenated form landclaim stores.

## other languages

save the [message definitions](#message-definitions) as `api.proto`, compile it with
your language's protobuf tooling and speak the same bytes over `send_ipc_message("landclaim", …)`.
the package is `landclaim.api.v1`. send an encoded `Request`, read an encoded
`Response`. there is no dependency on any rust crate.

## operations

every `Request` has a `version` and one body; every `Response` has a `version` and
one body (a result or an `Error`).

| request | response | notes |
|---|---|---|
| `GetBlocks` | `Blocks` | a player with no record reports `accrued` 0 and their real `used`. reads never create records. |
| `AddBlocks` | `Blocks` | `amount > 0`. not subject to the play-time accrual cap. |
| `TakeBlocks` | `Blocks` | `amount > 0`. atomic check-and-take: `INSUFFICIENT_BLOCKS` (with `available`) if `remaining < amount`, and nothing changes — so you can use it to charge players. |
| `SetBlocks` | `Blocks` | sets `accrued`; must be `>= 0`. |
| `GetClaim` | `Claim` | `NOT_FOUND` for an unknown id. |
| `ClaimAt` | `ClaimAtResult` | the most specific claim at the position (a subdivision wins over its parent). unset claim = unclaimed. |
| `ListClaims` | `ClaimList` | `owner` empty = every claim; includes subdivisions. ascending id; `after_id` absent = from the start (id 0 included), present = strictly greater; `limit` 0 = 100, above 1000 is `INVALID_ARGUMENT`. `more` is true when claims remain. |
| `CanAct` | `CanActResult` | the protection decision: admins bypassing protection are allowed; unclaimed land is allowed (`claim_id` unset); otherwise trust with subdivision inheritance. `TRUST_LEVEL_UNSPECIFIED` is `INVALID_ARGUMENT`. |
| `CreateClaim` | `Claim` | normal rules: min/max size, no overlap, the 20-claim limit, and the owner's claim-block budget unless `free`. empty `owner_name` falls back to the last-known name, then `"unknown"`. |
| `CreateSubdivision` | `Claim` | owned by the parent's owner; normal subdivision rules (inside the parent, no sibling overlap, no nesting, 50 per parent). |
| `DeleteClaim` | `DeleteResult` | deleting a top-level claim also deletes its subdivisions, all listed in `deleted`. |

### semantics worth knowing

- **uuids** are 16 bytes; any other length is `INVALID_ARGUMENT`.
- **worlds** are dimension ids exactly as landclaim stores them, e.g.
  `"minecraft:overworld"`. not validated against the server's worlds in v1; an
  empty world is `INVALID_ARGUMENT`.
- **record creation.** `AddBlocks`, `TakeBlocks`, `SetBlocks` and `CreateClaim` on
  a player with no record first create one with the configured initial grant (as
  joining would), with no name and — importantly — **no `last_seen` update**, so an
  api call cannot keep an inactive player's claims from expiring. failed writes
  change nothing.
- **`Claim.explosions_allowed`** is the effective, top-level setting: a subdivision
  reports its parent's value.
- **pagination.** leave `after_id` unset for the first page — it lists from the
  smallest id (id 0 included) — then set it to the last returned id for each next
  page. `ListClaims` scans all claims on every call (fine at normal scale), so page
  with a reasonable `limit` rather than polling tightly.

## error codes

`Response.body` may be an `Error { code, message, available }`. `available` is set
only for `INSUFFICIENT_BLOCKS` (the claim blocks the player has left).

| code | meaning |
|---|---|
| `MALFORMED` | not a `Request`, or missing its version. |
| `VERSION_MISMATCH` | the caller's **major** version differs from the server's. |
| `UNKNOWN_REQUEST` | the request had no body, or one this server does not know. |
| `INVALID_ARGUMENT` | bad uuid, empty world, non-positive amount, oversized limit, unspecified trust level, … |
| `NOT_FOUND` | claim or parent id does not exist. |
| `TOO_SMALL` / `TOO_BIG` | claim rectangle outside the size limits. |
| `OVERLAPS` | claim rectangle overlaps another claim. |
| `TOO_MANY_CLAIMS` | the per-player claim limit (or per-parent subdivision limit) is reached. |
| `OUTSIDE_PARENT` | a subdivision is not fully inside its parent. |
| `INSUFFICIENT_BLOCKS` | the owner lacks the claim blocks for the area; `available` says how many are left. |

## versioning

every message carries a `Version { major, minor, patch }`; `SPEC_VERSION` starts
at `1.0.0` and is independent of the landclaim plugin version.

- **compatibility is by major version only.** a differing minor or patch is served
  normally; a differing major yields `VERSION_MISMATCH`.
- **additive changes** (new operations or fields) bump the minor version. unknown
  fields are ignored by protobuf, and an unknown request body is `UNKNOWN_REQUEST`,
  so old and new peers interoperate.
- landclaim's handler **always** answers with a typed `Response` (even for
  undecodable input, which is `MALFORMED`). a transport-level `Err` therefore only
  ever means landclaim is not installed or not loaded.

## auditing and safety

every *successful* write is logged by landclaim at `info`, naming the calling
plugin, the effect, and your `reason` when given. plugin names are not guaranteed
unique by pumpkin, so the logged sender is trustworthy only for honest plugins —
installed plugins are trusted code. all claim invariants are enforced through the
same code paths as the in-game commands; the api adds no bypass beyond `free` on
`CreateClaim`.

## message definitions

```proto
syntax = "proto3";

package landclaim.api.v1;

message Version {
  uint32 major = 1;
  uint32 minor = 2;
  uint32 patch = 3;
}

enum TrustLevel {
  TRUST_LEVEL_UNSPECIFIED = 0;
  TRUST_LEVEL_ACCESS = 1;
  TRUST_LEVEL_CONTAINER = 2;
  TRUST_LEVEL_BUILD = 3;
  TRUST_LEVEL_MANAGE = 4;
}

enum ErrorCode {
  ERROR_CODE_UNSPECIFIED = 0;
  ERROR_CODE_MALFORMED = 1;
  ERROR_CODE_VERSION_MISMATCH = 2;
  ERROR_CODE_UNKNOWN_REQUEST = 3;
  ERROR_CODE_INVALID_ARGUMENT = 4;
  ERROR_CODE_NOT_FOUND = 5;
  ERROR_CODE_TOO_SMALL = 6;
  ERROR_CODE_TOO_BIG = 7;
  ERROR_CODE_OVERLAPS = 8;
  ERROR_CODE_TOO_MANY_CLAIMS = 9;
  ERROR_CODE_OUTSIDE_PARENT = 10;
  ERROR_CODE_INSUFFICIENT_BLOCKS = 11;
}

message Error {
  ErrorCode code = 1;
  string message = 2;
  int64 available = 3;
}

message Blocks {
  int64 accrued = 1;
  int64 used = 2;
  int64 remaining = 3;
}

message Trust {
  oneof subject { bytes player = 1; bool everyone = 2; }
  TrustLevel level = 3;
}

message Claim {
  uint64 id = 1;
  string world = 2;
  int32 min_x = 3; int32 min_z = 4; int32 max_x = 5; int32 max_z = 6;
  bytes owner = 7;
  string owner_name = 8;
  optional uint64 parent_id = 9;
  bool explosions_allowed = 10;
  bool inherit_nothing = 11;
  repeated Trust trusts = 12;
  uint64 created_at = 13;
}

message GetBlocks { bytes player = 1; }
message GetClaim { uint64 id = 1; }
message ClaimAt { string world = 1; int32 x = 2; int32 z = 3; }
message ListClaims { bytes owner = 1; optional uint64 after_id = 2; uint32 limit = 3; }
message CanAct { bytes player = 1; string world = 2; int32 x = 3; int32 z = 4; TrustLevel level = 5; }

message AddBlocks { bytes player = 1; int64 amount = 2; string reason = 3; }
message TakeBlocks { bytes player = 1; int64 amount = 2; string reason = 3; }
message SetBlocks { bytes player = 1; int64 accrued = 2; string reason = 3; }
message CreateClaim {
  bytes owner = 1; string owner_name = 2; string world = 3;
  int32 x1 = 4; int32 z1 = 5; int32 x2 = 6; int32 z2 = 7;
  bool free = 8;
}
message CreateSubdivision { uint64 parent_id = 1; int32 x1 = 2; int32 z1 = 3; int32 x2 = 4; int32 z2 = 5; }
message DeleteClaim { uint64 id = 1; }

message ClaimAtResult { Claim claim = 1; }
message ClaimList { repeated Claim claims = 1; bool more = 2; }
message CanActResult { bool allowed = 1; optional uint64 claim_id = 2; }
message DeleteResult { repeated uint64 deleted = 1; }

message Request {
  Version version = 1;
  oneof body {
    GetBlocks get_blocks = 16;
    GetClaim get_claim = 17;
    ClaimAt claim_at = 18;
    ListClaims list_claims = 19;
    CanAct can_act = 20;
    AddBlocks add_blocks = 21;
    TakeBlocks take_blocks = 22;
    SetBlocks set_blocks = 23;
    CreateClaim create_claim = 24;
    CreateSubdivision create_subdivision = 25;
    DeleteClaim delete_claim = 26;
  }
}

message Response {
  Version version = 1;
  oneof body {
    Error error = 16;
    Blocks blocks = 17;
    Claim claim = 18;
    ClaimAtResult claim_at = 19;
    ClaimList claims = 20;
    CanActResult can_act = 21;
    DeleteResult deleted = 22;
  }
}
```
