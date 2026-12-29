# LandClaim

GriefPrevention-style land claims for [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin),
compiled to a WebAssembly plugin. Players claim rectangular land columns with a
golden shovel or `/claim`, grant tiered trust to other players, and the plugin
cancels grief actions (block break/place, container access, interactions) by
untrusted players inside claims.

## Features

| Feature | Details |
|---|---|
| Golden-shovel claiming | Right-click two opposite corners of *unclaimed* ground to create a rectangular claim. Clicking inside an existing claim is rejected (see resizing). |
| Auto-equip | Players receive a golden shovel on join and on respawn if they don't already carry one (skipped for spectators / full inventories). |
| Starter claim | A player with no claims who places a chest on unclaimed ground gets an 11x11 claim around it automatically. |
| Claim-block economy | Claimed area costs claim blocks. Players start with 200 and earn 10 per hour played (both configurable); admins bypass and can grant blocks. |
| PVault currency (optional) | If [PVault](https://github.com/vyPal/PVault) is installed, players can `/buyclaimblocks` (and, when enabled, `/sellclaimblocks`) using the server currency. Fully optional — without PVault the time-accrual economy is unchanged. |
| Claim expiry | **Off by default.** When enabled (`claim_expiry_days` > 0), claims of players offline longer than that are deleted hourly. |
| Explosion control | Explosions can't damage blocks inside a claim unless its owner runs `/claimexplosions`, and blasts lit within `explosion_buffer_blocks` (default 8) of a claim are cancelled too. Set `block_explosions_in_wilderness` to stop explosions everywhere outside claims. |
| Configuration | `data/config.json`, created with defaults on first run: `claim_blocks_per_hour` (10), `initial_claim_blocks` (200), `max_accrued_claim_blocks` (0 = uncapped), `claim_expiry_days` (0 = off), `block_explosions_in_wilderness` (false), `explosion_buffer_blocks` (8, 0 = off), `trapped_cooldown_seconds` (300, 0 = off), `pvault_enabled` (true), `claim_block_buy_price` (100), `claim_block_sell_price` (0 = selling off), `max_purchase_blocks` (10000). |
| Entry/exit notices | Crossing any claim border shows an actionbar notice ("Entering X's claim" / "Leaving X's claim") for every player, tool in hand or not. |
| Claim resizing | Right-click a corner of your own claim with the shovel to pick it up, then right-click the new corner location (the opposite corner stays fixed). |
| Subdivisions | Carve a claim you own into child plots with `/subdivideclaims` + the golden shovel. Plots are free, inherit the parent's trust (toggle with `/restrictsubclaim`), can't be nested, and are deleted with the parent. |
| Selection reset | Putting the golden shovel away (switching hotbar slot or dropping it) forgets any pending corner/resize; selections also expire after 5 minutes. |
| `/claim radius <n>` | Create a square claim (radius 3–64) centered on you. |
| Stick inspection | Right-click a block to see the claim owner, bounds and your trust. |
| Tiered trust | `access` < `container` < `build` < `manage`; higher implies lower. |
| Public trust | Trust the literal `public` to allow everyone. |
| Claim HUD | Hold the golden shovel or stick and walk: the actionbar shows the claim at your position (owner, bounds, your trust) or "Wilderness", plus your pending corner A. |
| Phantom-block borders | Client-side glowstone corners + gold-block edge markers (GriefPrevention style) shown on claim create/resize/inspect and when walking into a claim holding the shovel or stick; auto-revert after 30 s. Java clients only. |
| JSON persistence | Atomic saves; autosave every 100 ticks + on unload. |
| Admin bypass | `/claimadmin ignore` to walk through protection; delete/inspect any claim. |

Claim constraints: minimum side 5, minimum area 100 blocks, maximum side 512,
maximum area 65 536 blocks, no overlaps (per world), maximum 20 claims per player.
Claims span the full Y range (column claims).

## Protection matrix

Checks are skipped when there is no claim at the position, the actor is the claim
owner, or the actor has admin-ignore enabled. Otherwise the following trust is
required, and the action is cancelled (with a rate-limited red message) if the
actor lacks it:

| Event | Position checked | Required trust |
|---|---|---|
| Block break (by a player) | block | build |
| Block place | block | build |
| Bucket empty / fill | block | build |
| Right-click a container (any chest except ender chests, shelf, furnace, hopper, shulker box, vault, …) | clicked block | container |
| Right-click an access block (doors\*, trapdoors\*, buttons, levers, pressure plates, fence gates, beds, bells) | clicked block | access |
| Right-click another interactable (lectern, jukebox, note block, repeater, comparator, anvil, beacon, flower pot, cake, candle, TNT, campfire, composter, cauldron, beehive, berry bush, respawn anchor, daylight detector, redstone wire, dragon egg, iron door/trapdoor) | clicked block | build |
| Use an item that changes a block (axe, hoe, shovel, shears, honeycomb, bone meal, brush, water bottle on dirt, dye on a sign, lead on a fence, …)\*\* | clicked block | build |
| Use an item that places something (boat, minecart, armor stand, item frame, painting, end crystal, cushion, spawn egg, lily pad) | clicked block and the spot it lands on | build |
| Hit a dragon egg | block | build |
| Attack / interact with an entity (including players) | the entity | container |
| Shoot an animal, mob, player, boat or minecart (arrow, trident, …) | the entity | container |
| Bed enter | bed | access |
| Sign edit | block | build |
| Block ignite (fire) | block | cancelled inside any claim |
| Block burn (fire destroying a block) | block | cancelled inside any claim in the same world |
| Liquid flow across a border | destination | cancelled when flowing into a claim from unclaimed land or another owner's claim |
| Explosion block damage (TNT, creeper, bed/anchor, …) | explosion origin + each block hit | blocks in a protected claim always survive; the whole blast is cancelled inside a claim unless it allows explosions (`/claimexplosions`), and within `explosion_buffer_blocks` of one; everywhere outside claims when `block_explosions_in_wilderness` is set |
| TNT priming | block | cancelled inside a claim that disallows explosions |
| Dispenser firing | the block in front of it | cancelled when that block is across a claim border, in either direction |
| Piston extend / retract | piston, its push line + every block it moves | cancelled when the movement would carry blocks across a claim border (into, out of, or between top-level claims) |

\* Iron doors and iron trapdoors require **build**, not access (they cannot be
opened by hand and are treated as redstone-operated).
\*\* Opening a container, door or other access block only needs that block's own
trust, whatever the player is holding, unless they are sneaking.

## Commands

Player-facing commands default to *allow*; admin commands default to op level 2.

| Command | Behavior |
|---|---|
| `/claim` | Your claim count plus a pointer to `/landclaim`. |
| `/claim radius <n>` | Create a claim of the given radius (3–64) centered on you. |
| `/landclaim` | List every command you can use, grouped by category; each usage is clickable. |
| `/abandonclaim` | Delete the claim you are standing in (owner or admin). |
| `/claimlist` | List your claims (id, world, bounds, size). |
| `/trust <player> [access\|container\|build\|manage]` | Grant trust (default `build`) in the claim you stand in; owner or `manage` only. `public` is accepted as a name. |
| `/untrust <player>` | Remove a player's (or `public`) trust in the claim you stand in. Works for offline players by last-known name, or by the ID shown in `/trustlist`. |
| `/trustlist` | Show the owner and trust entries for the claim you stand in. |
| `/trapped` | Teleport just outside the claim you are stuck in (players without build trust only). Probes up to 24 exit spots for safe ground — solid, non-liquid, two blocks of headroom — before falling back with a warning. Usable once every `trapped_cooldown_seconds` (default 5 minutes). |
| `/abandonallclaims` | Delete ALL of your claims at once. |
| `/transferclaim <player>` | Give the claim you stand in to another (online) player (subdivisions transfer with their parent). Refused if it would put them over the claim limit or their claim blocks. All trust in the claim is cleared. |
| `/subdivideclaims` | Switch the golden shovel to subdivision mode: right-click inside a claim you own to carve out a child plot. |
| `/basicclaims` | Switch the golden shovel back to normal (top-level) claiming. |
| `/restrictsubclaim` | While standing in a subdivision you own or manage, toggle whether it inherits the parent claim's trust. Once it is restricted, `manage` trust on the parent is not enough to switch it back. |
| `/claimexplosions` | Toggle whether explosions may damage blocks in the claim you stand in (owner or admin; inside a subdivision it toggles the top-level claim). |
| `/claimadmin ignore` | Toggle bypassing all protection (admin). Switches off when you log out or lose `landclaim:admin`. |
| `/claimadmin delete` | Delete the claim you stand in regardless of owner (admin). |
| `/claimadmin info` | Show claim details including id and owner UUID (admin). |
| `/claimadmin deleteall <player>` | Delete all claims of a player — online by name, offline by last-known owner name (admin). |
| `/claimblocks` | Show your claim-block balance: available, earned, used, and the earn rate (plus buy/sell prices when the PVault integration is active). |
| `/buyclaimblocks <amount>` | Buy `amount` claim blocks with PVault currency (charges `amount * claim_block_buy_price`). Requires PVault; withdraws first, credits blocks only on success. |
| `/sellclaimblocks <amount>` | Sell `amount` *unspent* claim blocks for `amount * claim_block_sell_price`. Disabled when `claim_block_sell_price` is 0. |
| `/claimadmin addblocks <player> <amount>` | Grant (or with a negative amount, take) claim blocks; works for offline players by last-known name (admin). |

Permission nodes: `landclaim:claim`, `landclaim:abandonclaim`, `landclaim:claimlist`,
`landclaim:trust`, `landclaim:untrust`, `landclaim:trustlist`, `landclaim:trapped`,
`landclaim:transferclaim`, `landclaim:subdivide`, `landclaim:claimexplosions`,
`landclaim:buyclaimblocks`, `landclaim:sellclaimblocks`, `landclaim:help` (all
default allow) and `landclaim:admin` (default op level 2). The golden shovel and the
starter claim need `landclaim:claim` too, and carving or resizing a subdivision
needs `landclaim:subdivide`.

## Subdivisions

Split a claim you own into **subdivisions** (child plots) to delegate parts of it
without handing over the whole claim. Run `/subdivideclaims`, then right-click two
corners inside your claim with the golden shovel; right-click a plot's corner to
resize it, and `/basicclaims` switches back to normal claiming. Subdivisions are
free — they cost no claim blocks and do not count against the 20-claim limit — must
stay fully inside their parent, may not overlap each other (edge-touch counts), and
cannot be nested further (max 50 per claim).

By default a subdivision **inherits** the parent claim's trust: anyone trusted on
the parent has the same access inside the plot, on top of any trust granted directly
on the plot with `/trust` while standing in it. Run `/restrictsubclaim` inside a plot
to toggle `inherit_nothing`, so only the plot's own trust (and the owner) apply —
useful for a locked vault inside an otherwise-shared claim. The owner of a
subdivision is always its parent's owner. Deleting a claim (`/abandonclaim` in the
parent) also deletes its subdivisions; deleting a plot (`/abandonclaim` inside it)
leaves the parent intact.

## PVault integration

The plugin can optionally let players trade the server's currency for claim
blocks through [PVault](https://github.com/vyPal/PVault). It is **entirely
optional**: if PVault is not installed the buy/sell commands simply report that
buying is unavailable, and the time-accrual economy works exactly as before.

- Prices in `data/config.json` are in **minor currency units** — with PVault's
  default `fraction_digits: 2`, a `claim_block_buy_price` of `100` is one whole
  coin per block. Amounts are displayed using PVault's own symbol and fraction
  digits (queried once and cached).
- **Operators must fund players first.** PVault's `starting_balance` defaults to
  `0`, so a fresh player has no money and `/buyclaimblocks` will report
  insufficient funds until they earn or are granted currency (via PVault's own
  commands or another plugin).
- Selling is **off by default** (`claim_block_sell_price: 0`). Set a non-zero
  sell price to enable `/sellclaimblocks`; it may not exceed
  `claim_block_buy_price` (a higher value is clamped down on load, with a warning,
  to prevent a buy-then-sell money loop).
- Buying withdraws currency **first** and credits blocks only on success; selling
  debits *unspent* blocks first and deposits currency, restoring the blocks if the
  deposit fails. PVault has no idempotency key, so a failed charge is never
  retried automatically — check `/balance` and try again.

## Plugin API

Other Pumpkin plugins — in any language — can read and change LandClaim state
over Pumpkin's plugin-to-plugin messaging: claim-block balances, claims
(get / find / list / create / subdivide / delete), and "can this player do X
here?". The contract is Protocol Buffers, versioned and stable. See **[docs/API.md](docs/API.md)** for the Rust quick start,
using it from other languages, the full operation and error tables, and the
versioning policy.

## Dependency policy

`pumpkin-plugin-api` comes from crates.io. `Cargo.lock` is committed, so builds are
reproducible; new upstream code only enters on an explicit `cargo update`, which
stays within `0.3.x`. After updating, check it and boot the result on a real
server, since a WIT mismatch only shows up at load time:

```sh
cargo update -p pumpkin-plugin-api
cargo test --target x86_64-unknown-linux-gnu && cargo clippy -- -D warnings
```

## Building

[`rust-toolchain.toml`](rust-toolchain.toml) selects a Rust version with the
`wasm32-wasip3` target Pumpkin 0.3 plugins need, and rustup installs both:

```sh
cargo build --release
```

The artifact is `target/wasm32-wasip3/release/landclaim.wasm`
(`.cargo/config.toml` sets `wasm32-wasip3` as the default target).

Run the pure-core unit tests on the host:

```sh
cargo test --target x86_64-unknown-linux-gnu
```

## Installing

Copy the built component into your server's plugin folder:

```sh
cp target/wasm32-wasip3/release/landclaim.wasm /path/to/server/plugins/
```

The plugin declares the `fs.read.data` and `fs.write.data` capabilities and stores
its data at `plugins/data/landclaim/claims.json` (the folder name matches the
plugin's metadata name, `landclaim` — lowercase because Pumpkin permission
namespaces are case-sensitive and the nodes are `landclaim:*`). A corrupt file is backed up to
`claims.json.bak` and the plugin starts with an empty store rather than
overwriting it.

## Known limitations

These stem from gaps in the current Pumpkin WASM plugin API:

- **Borders are Java-only** — claim borders are drawn with per-player
  phantom-block packets, which Bedrock clients don't receive; Bedrock players get
  the actionbar HUD but no block markers. Marker block state ids
  (glowstone/gold block) are resolved by name at runtime; there is no hardcoded
  fallback because state ids shift between Minecraft versions, so if resolution
  ever fails borders are skipped (and logged) rather than drawn with the wrong
  block.
- **Explosions near a claim are cancelled whole** — the entire explosion is
  cancelled when its origin lies in a protected claim or within
  `explosion_buffer_blocks` of one. A large explosion further out spares the
  claim's blocks but can still hurt entities inside it (raise the buffer, or set
  `block_explosions_in_wilderness`).
- **Piston reach is approximate** — the check cancels when the 12-block push line
  (vanilla maximum) would cross a claim border. This over-approximates a sticky
  retract's shorter pull, so some border-adjacent redstone may be stopped
  conservatively. Vertical pistons are only stopped when slime or honey would
  drag blocks from another claim along.
- **Liquid on both sides of a border** — Pumpkin (as of 0.3.1) does not report where
  a flow came from, so the check looks for liquid next to the destination. When
  there is water (or lava) on both sides of the border, the flow is allowed.
- **Droppers are not covered** — Pumpkin fires no event for them, so one next to a
  claim can still throw items into it.
- **Cross-world imprecision for world-less events** — the ignite and TNT-prime
  events carry no world id, so those checks match a position against claims in
  *any* world, and may cancel an action for a claim in the wrong world.
- **Some decorations can still be shot** — Pumpkin gives plugins no way to stop an
  arrow or other projectile from hitting item frames, paintings, armor stands, end
  crystals or cushions, so those are only protected from direct hits and clicks.
- **Trust requires the target online** — there is no offline UUID lookup in the API,
  so a player must be online to be trusted (except the literal `public`).
- **`/claim radius 3` and `4`** produce a 7×7 (49) / 9×9 (81) area, which is below
  the 100-block minimum and is rejected as too small; use radius ≥ 5.

## Compatibility

Built with `pumpkin-plugin-api` `0.3.0` (WIT package `pumpkin:plugin@0.2.0`). The
same `landclaim.wasm` is tested on Pumpkin `0.3.0` (Minecraft 26.4) and `0.3.1`
(Minecraft 26.4.1). Pumpkin 0.3 removed the older plugin API, so LandClaim 0.1.5
and earlier do not load on it, and this version does not load on Pumpkin 0.2.
The currency integration is tested to load alongside PVault 1.1.0.

Pumpkin asks the console to approve each plugin's permissions (this plugin
requests `fs.read.data` / `fs.write.data`) the first time it loads, and again
whenever the plugin file changes. To pre-approve, add to `pumpkin.toml`:

```toml
[plugins.overrides.landclaim]
allowed_permissions = ["fs.read.data", "fs.write.data"]
```

## License

Copyright (C) 2026 NekoRem.

LandClaim is licensed under the [GNU General Public License v3.0](LICENSE)
(`GPL-3.0-only`). The API crate, [`crates/landclaim-proto`](crates/landclaim-proto),
is licensed under the [MIT License](crates/landclaim-proto/LICENSE), so plugins
under any license can use it.
