# Quaternius Ultimate Base Characters

CC0. Source: https://quaternius.com/

Copied from `apps/friendslop/godot-friendslop/assets/characters/quaternius_ubc`
rather than shared, because LFS blobs are routed by path prefix
(`tools/lfs/remotes.tsv`) and friendslop's prefix does not cover `apps/arcade`.
Forgejo dedups content across the KBVE org, so the same OIDs are registered
against a second repo rather than stored twice.

Godot's `.import` sidecars and `quaternius_bone_map.tres` were left behind —
they describe Godot's humanoid retarget profile, which bevy has no use for.

## Skeleton

65 joints, Unreal Engine 5 mannequin naming. The same triples address a limb in
every engine lane here:

| limb      | root         | mid          | tip      |
| --------- | ------------ | ------------ | -------- |
| left leg  | `thigh_l`    | `calf_l`     | `foot_l` |
| right leg | `thigh_r`    | `calf_r`     | `foot_r` |
| left arm  | `upperarm_l` | `lowerarm_l` | `hand_l` |
| right arm | `upperarm_r` | `lowerarm_r` | `hand_r` |

Each is a direct parent→child chain, which is what `kinetree::IkLimbBones`
requires.

There are **no twist bones**. A rig with `lowerarm_twist_01` can spread an
authored wrist roll down the forearm; this one cannot, so extreme roll shears
the skin. 30 of the 65 joints are fingers — a crowd LOD should stop at `hand_*`.

## Contents

- `models/` — 8 base bodies (Regular/Teen × Male/Female × FullBody/OnlyHead),
  64 modular outfit pieces under `outfits/`, hair under `hair/`.
- `animations/` — `UAL1.glb` (120 clips) and `UAL2.glb` (134 clips), both
  keyed against the same 65-joint skeleton.

## Textures

`textures/` is BC7 in a DDS, converted from the pack's 4K PNGs by
`kbve-bevy-characters` against `textures.json`, which is the one record of what
each set is called and which glTF URI it replaces. Armour is 1024 and bodies
and hair are 512, because a dressed character shows skin only at the head.

BC7 rather than Basis in a KTX2, and the reason is the browser rather than
quality. Basis is the better idea -- one file transcoded at load into whatever
block format the adapter turns out to offer -- and it cannot be built for wasm:
bevy's `basis-universal` feature pulls a crate whose build script compiles the
Basis _encoder_, which is hosted C++, and wasm32-unknown-unknown has no libc.
BC7 through bevy's `dds` feature is pure Rust and needs no transcode.

The trade is coverage, not size: BC is desktop. A mobile browser wants an ASTC
build beside this one, which is another output of the same pipeline.

Eye maps stay PNG. They are 36KB and 15KB, small enough that block compression
buys nothing.

## Wearing it

`mmorpg::wardrobe` dresses a character out of the modular pieces. Nothing is
merged in Blender: every file here lists the same 65 joints in the same order,
so a piece's skin is handed the body's joint entities at spawn and the piece's
own skeleton is dropped.
