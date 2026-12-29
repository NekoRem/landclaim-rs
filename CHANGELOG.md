# Changelog

## 0.1.7

**Fixed**

- Untrusted players can no longer use these in a claim: copper chests, shelves,
  vaults, beehives, cauldrons, respawn anchors, daylight detectors, candles, bells,
  berry bushes, redstone wire and dragon eggs.
- Untrusted players can no longer change a claim with tools and items, such as
  stripping logs, tilling dirt, or placing boats, minecarts, armor stands and item
  frames.
- Animals and other entities are protected by where they are, not by where the
  attacker is standing.
- Untrusted players can no longer shoot animals, players, boats or minecarts in a
  claim. Item frames, paintings and armor stands can still be shot.
- `/untrust` now works on offline players, and `/trustlist` shows their names.
- The golden shovel and the starter chest now respect the `landclaim:claim` and
  `landclaim:subdivide` permissions.
- `/claimadmin ignore` now switches off when you log out or lose op.
- You can no longer finish resizing or subdividing a claim after giving it to
  someone else.

**Changed**

- `/transferclaim` is refused if the new owner is out of claims or claim blocks, and
  it clears everyone's trust in the claim.
- Once a subdivision is restricted with `/restrictsubclaim`, being a manager of the
  main claim no longer lets you switch it back.

## 0.1.6

**Added**

- Dispensers can no longer fire across a claim border.
- `/trapped` can only be used once every 5 minutes. Server owners can change this
  with `trapped_cooldown_seconds` in the config (0 turns it off).

**Fixed**

- Water and lava can no longer flow into a claim from outside. They still flow
  between neighbouring claims with the same owner.
- Slime and honey blocks can no longer drag blocks across a claim border.
- Explosions in a claim that allows them no longer damage a protected claim next
  door.
- Explosions and pistons in one world are no longer blocked by a claim at the same
  spot in another world.
- When a command is refused, the reason now shows on its own in red, without "Could
  not parse command" in front of it.

**Changed**

- Updated for Pumpkin 0.3 (Minecraft 26.4). Update Pumpkin and LandClaim together:
  this version won't load on older servers, and older versions won't load on the
  new one. If you use PVault, update it to 1.1.0 as well.

## 0.1.5

**Fixed**

- Fire can no longer burn away blocks inside a claim.

**Changed**

- Updated for the latest Pumpkin server. Update Pumpkin and LandClaim together:
  this version won't load on older servers, and older versions won't load on the
  new one.

## 0.1.4

**Added**

- `/landclaim` lists every command you can use — click one to fill it in.
- Other plugins can now work with LandClaim, for example to give claim blocks or
  create claims.

**Changed**

- Updated for Minecraft 26.3. Update Pumpkin and LandClaim together: this version
  won't load on older servers, and older versions won't load on the new one.

## 0.1.3

No gameplay changes. Updated to run on the latest Pumpkin server — older
servers can no longer load this version, and older plugin versions will not
load on the new server.

## 0.1.2

**Added**

- Explosions no longer damage claimed land — creepers, TNT, beds, respawn
  anchors and end crystals. TNT can't even be lit inside a claim, and blasts set
  off just outside a claim can no longer reach in.
- Claim owners can allow explosions on their own land with `/claimexplosions`.
- Pistons can no longer push or pull blocks across a claim border.
- Signs in a claim can only be edited by players with build trust.
- Buy and sell claim blocks with server currency: `/buyclaimblocks` and
  `/sellclaimblocks`. Needs the PVault economy plugin; an admin has to give
  players money before they can buy.

**Limitations**

- An explosion near a claim is stopped completely, even if only part of it would
  have reached in.
- Claims at the same coordinates in different worlds are treated as one for
  explosions and pistons.

## 0.1.1

**Added**

- Subdivisions: carve a claim you own into plots with `/subdivideclaims`. Plots
  are free, share the claim's trust unless you run `/restrictsubclaim`, and go
  away with the claim. `/basicclaims` returns to normal claiming.
- Claim blocks: everyone starts with 200 and earns 10 per hour played. Check
  yours with `/claimblocks`.
- Claims of players who have been away a long time can expire (off by default).
- Resize a claim by right-clicking one of its corners and placing it elsewhere.
- A golden shovel is handed out on join and after you die.
- Your first chest automatically claims the land around it.
- Claim details on the actionbar while holding the shovel or stick, notices when
  you enter and leave a claim, and glowing claim borders.
- `/trapped` to escape a claim you are stuck in, `/abandonallclaims`, and
  `/transferclaim` to hand a claim to another player.

**Fixed**

- The server crashing when a claim was made.
- Messages appearing three times for a single click.
- Claim borders not showing up, or looking like scattered blocks.

## 0.1.0

Claim land with a golden shovel or `/claim`, trust other players at four levels
(access, container, build, manage), and keep everyone else from breaking or
placing blocks, opening containers, using doors, harming animals, and setting
fires or spilling liquids inside your claim.
