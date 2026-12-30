# rareicon_world

RareIcon's deterministic world: the noise the ground is made of, and the grid it
is addressed by.

## Why it is a crate

The client draws this world. The server rules on it — is there a tree here to
cut, does this slime have ground to stand on, could a player claiming to be here
actually be. Neither sends the other a single tile.

That works because **the world is not data, it is a function**. There is no seed
and no save: `hash` of a lattice coordinate decides everything, so two machines
agree about every pond and every tree without exchanging a byte. What they do
have to exchange is only where that function has been *contradicted* — a felled
tree, a mined stone — and those are sparse, small, and keyed by the same
coordinates the generator uses.

None of which holds if the two ends compute different numbers. Carrying that
invariant is the whole reason this code left the game binary.

## Determinism is load-bearing

The arithmetic here is deliberately boring: adds, multiplies, comparisons, and
integer mixing. No `sin`, no `powf`, no `sqrt`, no `mul_add`.

That is not squeamishness. Rust will not fuse or reassociate plain IEEE-754
arithmetic, so `+` and `*` are bit-identical on x86_64 and aarch64 — but the
transcendentals come from the platform's libm and may differ in the last bit
between one machine and the next. One bit is enough: a shoreline threshold
straddled by a rounding difference puts water on the server where the client
drew grass, and a player walks into a pond nobody can see.

`noise.rs` carries golden tests that pin the field and the hash against exactly
that. If they fail and the change was deliberate, understand what it means
first — **the whole world moved.** Every tree, every pond, and every saved delta
that recorded a cut tree by its cell now points somewhere else.

## What belongs here

The line is **what decides** against **what draws**.

| Here | Not here |
| ---- | -------- |
| whether a tile is under water | which of three greens the grass beside it is |
| a tree's lattice cell | the 3,000 lines that rasterise its trunk |
| which chunk a position is in | what a chunk's tilemap looks like |

The server needs the left column and would pay for the right one in compile
time, binary size, and dependencies it has no use for.

## Features

| Feature | Adds | For |
| ------- | ---- | --- |
| *(none)* | — | the server, which only computes with these types |
| `bevy` | `Component` derive on `ChunkCoord` | the client, which puts them on entities |

## License

MIT
