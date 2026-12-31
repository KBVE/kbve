# rareicon/game

A 2D MMORPG client built on [Bevy](https://bevy.org) 0.19. Strictly 2D: the
crate enables bevy's `2d` feature group and nothing from `3d`.

## Layout

```
game/
  Cargo.toml     workspace member, binary `rareicon`
  version.toml   release version, bumped by hand
  assets/        sprites and fonts (bevy's asset root); the ground uses none
  src/
    main.rs      app wiring and the order systems run in
    chunk.rs     chunk and tile coordinates -- pure maths, no systems
    terrain.rs   which tile of which layer covers which square of the world
    tileset.rs   generates every layer's tileset from its colours
    world.rs     streams chunks in and out, and stacks the ground's layers
    footprints.rs  prints the player leaves, which fade and go
    player.rs    the local player and its movement
    camera.rs    the 2D camera and how it follows
```

## The ground

The ground is a stack of layers, not one tilemap. The bottom is opaque grass and
everything above is an overlay with holes in it, drawn in order, so a chunk costs
one draw call per layer. Today that is grass, then bare earth, its two lighter
shades, a step along each edge inside it, the detail
strewn over it, its damp hollows, the shadow around the rim of a patch, the moss
on the grass outside that rim, and the scatter that breaks it up. Twelve
layers, with dry grass below the earth -- the last four of those share one
tileset.

Every shade of earth requires bare earth at the same corner, and the three are
read from one texture field at rising marks, so they nest: a shade can never
appear over grass, and the palest sits inside the middle one. That texture field
runs at about the grass's grain, because a patch drawn in one flat colour reads
as a hole in the ground rather than as earth.

The rim of a patch is one more layer on top of all of it: a narrow band of
shadow just inside the earth's edge, which is what makes the grass read as
standing over ground worn through rather than as a stain painted on it. It is
cut from the same field at the same threshold as the earth, so it follows the
same blade fringe exactly, and it rides on the earth's own corner mask minus the
tiles that are all earth and so have no edge in them.

How far in the band reaches is measured on the field *without* the fringes,
though. On the full field the fringe swings a pixel a third of a step either
way, so pixels well inside a patch read as near its edge and the inside comes
out speckled with shadow. The outer edge is the fringed one; the depth is the
smooth one.

That rim is lit rather than uniform. The corner field's own slope says which
way an edge faces, so the lip is deep where the turf stands between the sun and
the earth and shallow where it does not, with enough left on the far side that
the shadow still reads as one edge carrying on. A coarse field varies it along
its length on top of that, because an overhang is not a machined part.

Outside the rim, on the grass, is moss: the one band that is thicker on the side
of a patch facing away from the light, because it is a thing that grows in the
shade rather than a shadow. It keeps its own ambient, higher than the shadow's,
or it vanishes from every lit edge and the ones it survives on read as a
different kind of ground.

All four of those -- the shadow inside the edge, the moss outside it, and the
scatter of each material into the other -- are one tileset and one draw call a
chunk, not four. They share a mask and a fringe and no pixel belongs to two of
them, so the only thing four layers bought was four draw calls. The order they
used to be drawn in is the order of a match now, which is what decides who wins
where two do overlap: a tuft stands on the shadow, worn earth lies over the
moss. That trade is worth making wherever it can be, because a layer is cheap to
add and a draw call a chunk is not, so the count only ever goes up unless the
things that can share do.

Even fringed, though, that edge is still one line, and two materials meeting on
one line read as two materials meeting on a line. So the last two layers scatter
each into the other: earth worn through out in the grass, tufts of grass left
standing on the earth. Both thin out with distance from the boundary and are
clumped along it by a coarse field, so some stretches of an edge are chewed up
and others are nearly clean. An even scatter hugging the line reads as a dotted
line drawn beside it, which is the failure this is avoiding.

They are layers rather than holes cut in the earth: a hole would show through
the shades above it too, and those are drawn from their own corner masks, so a
shade would be left floating over the grass showing through the hole.

Inside a patch, the three earths meet along soft contours, which is a band of
paint rather than ground. Each contour gets a step: a pale line along the top of
the paler band and a dark one on the earth below it, thin enough to read as
relief rather than as an outline drawn around a shade.

Over all of it goes one layer of detail -- cracks along the contour of a smooth
field, two-by-two stones with a dark pixel under each, and single dark pixels of
grit. All three are gathered by coarse fields rather than spread evenly, because
an even scatter at any density reads as the material being gravel, and a lattice
with one chance per cell is a grid whatever the odds are.

Each version is generated twice, dry and wet. Ground cracks as it dries, so a
crack under standing water is one that formed and then drowned; the wet set
keeps the grit and the stones, which do lie under water, and a tile inside a
hollow asks for it. Six versions of each, dry and wet, is 192 layers.

That layer is the only overlay with versions of each tile. Every tile deep
inside a patch carries the same corner mask, so a single version of it would
stamp the same stones across the whole patch and draw the tile grid in the
middle of the ground. Eight versions of sixteen masks is 128 layers, half the
budget. Their edges come from the earth's own variant, not their own: given its
own fringe a version would scatter pebbles over the grass wherever the two
fringes disagreed.

Trails are not a layer at all. A trail is another thing that wears the ground
down to earth, so it is one more contributor to the dirt field, and everything
the earth already does -- its three shades, its grit and stones, the shadow and
moss and scatter along its verge -- applies to a trail without another line of
code, because a trail is made of the same stuff.

It is drawn along the middle of a smooth field rather than thresholded out of
one. The contours of smooth noise are long connected wandering lines, which is
what a path is; a level set of it is blobs, however the threshold is picked.
But how far a value sits from that middle says nothing about how far the ground
does: where the field is flat, a band of values spans tens of tiles and the
trail swells into a clearing, and where it is steep the same band is a thread.
Dividing by the field's own slope turns a distance in values into a distance in
tiles, and the trail keeps its width. The slope costs four more samples of a
warped three-octave field, so it is only taken near the middle, where a trail
could plausibly be.

Two things beyond the earth use the same machinery. A patch's hollows, where
it holds water: read from the same field the patch is at a mark well past the
one that makes the ground bare, so a hollow is always deep inside a patch and
never straddles its edge. It is read from the field's broad shape without the
grain that roughens a patch's edge -- a hair's width of noise is invisible along
a ragged edge and a mess anywhere a ring is drawn around the result, because
every speckle-hole grows a ring of its own. The hollow sits above the shades and
their steps, which belong to dry ground, and below the detail, because a hollow
drawn as one flat colour is a hole cut in the ground.

Dry, sun-bleached grass on its own slow field, two straws where the green grass
has three greens -- and the paler straw is read from the *grass's* tone field,
not one of its own, so a dry patch carries the same texture the green grass has
at the same place. Drawn as one flat colour it is a slab of paint that hides the
only thing making the field read as ground.


That structure is the only way the ground takes more materials. A single tileset
holding every combination of every colour grows as N to the fourth: three greens
is 81 tiles, but a fourth colour would want 256 before a single variant, which is
the entire array-layer budget. An overlay is one colour, present at a corner or
not, so it is 16 tiles however many layers there are.

An overlay cannot replace the grass, though. Two nested overlays whose corners
happen to agree draw the same shape, so the upper hides the lower and any band
between them vanishes. That is exactly the tile spanning three greens described
below, so the grass keeps its own three-green tileset.

## Trees, so far

Roots, a root collar, a trunk and its boughs -- no leaves. These are what set a
tree's silhouette, its scale, and where the canopy will hang, and no amount of
foliage rescues them if they are wrong.

**The cheat.** A tree here is not an overhead view and is not trying to be. Seen
truly from above, a trunk is a circle with roots around it, which reads as a
stump. What a top-down game draws instead is a hybrid: the ground around the
tree is seen from above, so the roots splay out flat and foreshortened, while
the trunk is seen from the side and stands up the screen. The root collar is the
join between the two, which is why it is the widest part of the drawing.

The cheat has a bill attached, and the bill is at the foot. A trunk is a
cylinder seen from the side, so the stroke that draws it ends in a disc -- and
at the bottom that disc hangs a trunk's width *below* the line the tree stands
on. What that draws is a stake driven into the earth with some spikes around
it. So everything that stands up is stamped into a mask of its own and cut off
flat a couple of rows past the ground line, and the flare covers the join. That
is what a flare is for.

**One primitive.** There is no "draw a trunk" and no "draw a root". There is a
`Growth` -- a centerline, a radius at each end, a taper curve and a seed -- and
a tree is four sets of arguments to it: the trunk goes up with a slow taper, the
roots go out and down with a fast one, the collar between them is short and fat
and tapers fastest, and a bough goes out and up with something in between. It stamps a run of discs along the centerline rather than
filling an outline, so a stroke can bend as hard as it likes without the fill
leaking or the shape pinching off.

**The flare is made of roots.** The first pass gave the collar a wide flare of
its own and let the roots run out from under it, and every root lost its thick
half to the lump it grew out of: what showed past the collar was the thin end,
so the tree stood on a skirt of spikes. Now the collar is barely wider than the
trunk and the roots are thick where they leave it, so the widening at the foot
is the roots themselves -- which is what a root flare is.

Three things come with that. Each root leaves the trunk at *its own height* up
the collar and sinks to the ground as it runs out, so the flare climbs the stem
at several places instead of ringing it at one; roots that all leave at the
ground line meet the trunk in a T and read as fins screwed onto a post. Heavy
roots sometimes fork partway along, which is what the eye reads as wood that
grew looking for water -- only sometimes, because a flare where every root forks
is a diagram of a root system. And where a root meets the earth it goes into it
gets one row of the deepest tone: the cast shadow is soft and says where the
tree is, but a hard line is what says where the wood stops.

Two things about it were wrong on the first pass and are worth keeping written
down. A root's *thickness* is foreshortened against the ground, but its *travel*
must not be foreshortened as hard, or a root heading towards the viewer covers
eight pixels, the collar covers seven and a half of them, and the tree comes out
a post with two side-nubs. And a root cannot be shaded the way the trunk is: the
trunk stands up, so light wraps around it in vertical bands, while a root lies
flat, so the light lands on its top edge. Shading roots by how far they sit
across the trunk clamps every one of them to the far edge of the trunk's own
bands, which draws them as flat dark wedges lying beside the tree.

The bark palette follows the Resurrected RPG sheet the rest of the art is
heading towards, which is worth writing down because it is not the obvious
choice: its wood is a desaturated brown whose *shadows go cool*, ending on a
blue-grey rather than a darker brown, and its tones sit closer together than a
photograph would suggest. Taking it literally did not work here -- theirs is a
trunk under a canopy, and read against grass at these sizes it came out pink
and flat. What carried over is the direction: less orange than before, and a
cool darkest tone.

Bark is three tones and a crevice, spread wider than a photograph of bark would
suggest: at sixteen pixels across, tones a few steps apart turn to mud and all
the roundness goes with them. The furrows are a few fixed channels running the
length of the trunk rather than a field sampled per pixel -- sampled per pixel
they come out as dark specks scattered over the bark, which is woodworm. Each
drops its pixel one step down the palette rather than straight to the crevice
tone, and none of them runs on the shaded side: a two-step drop paints a black
stripe on the lit face, and four of those is a picket fence, while a furrow on
the dark side is invisible except that it thickens the shade until that half of
the trunk is one flat mass.

**Rounding the trunk** took five tones across it, not three. Lit, body, dark and
stop draws a cylinder as two boards stood side by side, because the darkest tone
ends up on the outer edge -- and on anything round the outer edge of the shaded
side is not the darkest part of it. The darkest strip is a little inside, where
the surface has turned furthest from the light, and past it the rim comes back
up, lifted by light bouncing off the ground. So the ramp is lit, body, shade, a
core strip, and the bounce.

The last two are counted in *pixels* in from the edge rather than as a share of
the width, which matters: as a fraction, a slender tree has no room for either
and ends on its darkest tone, which is the flat board the whole thing is there
to avoid. A strip is one pixel wide on a thin trunk and one pixel wide on a
stout one. Finding that also turned up a real bug -- the swell makes the drawn
trunk wider than its nominal half-width, so the outermost pixels of real wood
were falling through to the limb rule, and the rim and core were being painted
on an interior pixel while the actual edge got whatever the limb rule made
of it.

**At the foot**, two things. The wood darkens a step over the last few pixels
before the ground, because the light reaching the base of a tree has the flare,
the roots and whatever grows round them in the way of it -- without it the trunk
is lit as evenly at the ankle as at the head. And the cast shadow is two
ellipses rather than one: the wide soft spill, and a much tighter pool right at
the trunk, nearly black where the wood meets the earth and thin a few pixels
out. One ellipse cannot be both, and stretching the wide one darker to fake it
puts a grey plate under the whole tree.

**The trunk forks.** Two or three limbs leave it, high up and nearly as thick as
the stem they leave, rather than a handful of thinner sticks off its sides --
which is what the reference does and what reads as a tree rather than a post
with arms. The base is flared and the roots that leave it are short prongs, not
the long wedges that were there before: at this size a root is a couple of
pixels of dark at the foot, and drawn any heavier it reads as a shelf fungus.

**A bare tree is its branching**, and one level of branching is not branching --
it is a trunk with sticks in it, which is what the first pass drew. A limb now
leaves the trunk, runs, and forks; each fork runs shorter and thinner and forks
again, until what is left is under a pixel and stops. What ends it is width
rather than depth, so a heavy bough carries three generations and a slight one
near the top carries a single twig -- otherwise every limb ends in the same
little fan. It is the same `Growth` at every level: only the length, the width
and the angle change.

**A limb has a shoulder.** Where one leaves the trunk it swells, and thins to
its running width within a few pixels -- the root collar's trick one tier up.
A limb of one width butted against a stem is a dowel in a hole and the eye
finds it every time. The shoulder has to fit *inside* the trunk, though: a
swell wider than the stem it sits on reads as a fork between two trunks rather
than a branch off one, which a test caught the moment the haunch went in. So
the width came out of the limb's run and went into its shoulder. Only the limbs
off the trunk get one; a fork out in the crown is two limbs of nearly the same
width parting, which is a different join and wants no shoulder.

Each limb also bows once across its own line, strongest in the middle and
nothing at either end, like the trunk's belly. That is separate from the pixel
of chew along the edge: it is the limb's own shape, and it is the difference
between a limb and a length of dowel.

**A fork is not two equal halves**, and pretending it is was what made the
crown dull. One child carries the limb on -- barely turned, most of its length,
nearly all of its width -- and the other leaves at a real angle, much shorter
and thinner; only the heavier limbs put out two of those rather than one. Split
evenly, every limb is the same little Y and the whole crown is one shape
repeated. With a dominant child there is a line to follow from the trunk out to
a twig, and everything else hangs off it.

**The twigs were blunt for a reason, and it was a bug.** Nothing could be drawn
under two pixels wide, because two passes conspired against it. The spur-filing
pass judged a loose pixel on its four orthogonal neighbours -- and every pixel
of a one-pixel diagonal line has none of those, so the whole twig was deleted as
damage. And a disc of less than half a pixel covers no pixel centre at all
unless it happens to land on one, so the stamps that survived came out as a
dotted line. Both are fixed at the source: a spur is now a pixel with nothing
touching it in *any* direction, and a stamp always paints the pixel its centre
falls in. A twig narrower than a pixel is still a twig one pixel wide; it is not
nothing.

That in turn moved where connectivity is guaranteed. A stroke used to hold
together because its producer worked out a step count from its length -- which
quietly stopped being true the moment limbs gained a bow, since a curved path is
longer than the straight line the count came from and the stamps spread to
match. `Growth::stamp` now walks *between* the points and fills whatever gap
they leave, so no two stamps are ever more than a pixel apart whatever the
producer did. One rule instead of four places to get it wrong, and getting it
wrong is silent until a connectivity test catches it three changes later --
which is exactly how it went.

The last split fans wider and runs longer than the ones above it, because three
short stubs a pixel apart merge into a solid patch at the end of every limb. And
only genuinely thick limbs put out two minor children: at the old threshold
every generation did, so one bough became twenty-seven limbs and the crown
closed up into a mass.

The other thing the crown was missing is the dark in the angle of a fork. It is
the one place on a tree where two pieces of wood shut the light out of the space
between them, and without it a fork is two limbs that happen to touch. It gathers
*below* the join rather than around it -- a disc centred on the join darkens the
top of the crotch too, which is the part the light actually reaches -- and only
where there is wood enough to shade it, because where two twigs part there is no
angle for it to gather in and darkening it anyway pocks the crown with holes.

The shrink from one generation to the next is the number that decides whether
this reads as a tree. Much above two thirds and the children are as big as the
parent, which is a bush; much below and they are stubs on a stick. A limb also
bends towards vertical over its own run and each child is turned a little
further that way at birth: held to the angle it left at, a tree is a diagram of
a tree, and a fork that splits evenly about its parent's line walks itself
sideways out of the picture over three generations.

The trunk's own top is a limb too. Capping it and hanging branches off the sides
draws a post with antlers; a stem carries on into the crown and divides like
everything else.

Boughs alternate sides as they climb, because a tree that puts three limbs out
to the left in a row falls over, and they leave the trunk flatter low down and
steeper higher up -- at one angle for all of them the tree is a coat rack. Each
is thick against the trunk *at the height it leaves it*, so a limb off the thin
top is a thin limb; one as wide as the stem it leaves is a fork, which is a
different tree.

### Walking behind one

A tree stands close to six tiles, and the draw order it sorts in wrapped every
chunk -- 32 tiles. So every tree within six tiles of a chunk's north edge, about
a fifth of them, drew *behind* a player standing behind it. That is not the seam
artefact the scheme was written to accept; it is the feature not working, and at
a tree's size it is unmissable.

The band now runs 2048 tiles before it wraps, which is the same trick costing the
same nothing and puts the failure under a third of a percent of trees. It does
not remove it -- any fixed key over an endless world has to wrap somewhere -- it
makes the wrap rarer than the spacing of the things that care. What bounds it at
the other end is the room between the ground stack below and the player's overlay
above, and the smallest difference an f32 can hold up there: every row still gets
a step four hundred times that, so a walker sorts smoothly through a tile.

**The canvas does not grow to fit the tallest tree.** The canvas is every tree's
cell in the atlas, so sizing it that way lets one tree waste the space of ten.
A limb's length is bounded by the room above where it starts instead, which
costs a shorter branch on the few trees that would have overrun -- which is also
what happens to a real tree that has run out of sky.

Their thin ends also taught the stamp two things. The wobble that roughens an
edge is scaled by how thick the stroke is there: at full strength it is nothing
against a trunk and most of a twig. And a stroke's step count is worked out from
its length rather than fixed, so the spacing between stamps is the constant --
sixteen steps holds a bough on a thick tree together and lets the same bough on
a thin one come apart into a dotted line at the tip, where the radius is under a
pixel and there is nothing to bridge the gap.

A stroke also has a slow **swell** along its length, separate from the wobble
that chews its edge. A trunk is not a tube of even width; it thickens and
narrows over a foot or two of its height, and without that its sides are two
straight lines and it reads as a plank however well the face is shaded. The
roughness cannot stand in for it -- roughness at that amplitude is a chewed
edge, not a thicker trunk.

**Variation** is one number per tree: how thick its wood runs, applied to the
trunk, the collar and the roots together. Height already varied and it was not
enough -- the eye reads a silhouette's proportions long before it reads its
height, so six trees of different heights still read as one tree drawn six
times. The girth carries into the footprint too, so a slender tree does not hold
the player off at a stout one's distance. How many furrows the bark splits into
varies as well, and there are ten drawings rather than six.

### Planting them

Trees are placed one to a cell of a five-tile lattice rather than one to a tile,
the way stones and flowers are. A tree is wider than a tile, so a per-tile roll
puts two trunks inside each other whenever neighbouring tiles both win, and
lowering the odds only makes that rarer -- which makes it worse, because then it
is a surprise. A cell wider than a tree cannot produce it at all. The tree is
jittered within its cell, well short of the edge, so the lattice does not show.

Cells straddle chunk seams, so the cells overlapping a chunk are walked with a
tile of margin and each tree is claimed by the chunk it actually stands in.
Claiming by cell instead plants a tree twice at a seam, or not at all.

**Collision is the trunk and nothing else.** The roots are drawn lying flat on
the ground and are meant to be walked over, the boughs are in the air, and the
canopy to come is higher still -- a footprint covering the drawing would be a
three-tile wall you cannot get behind. The footprint is an ellipse a little
narrower than the trunk's own foot and flattened the way everything lying on
the ground here is, which holds the player about six pixels north of the trunk:
under half a tile, so they are overlapping the wood when they are stopped.

That is the half of it the footprint can do. The other half is draw order. A
tree sorts by the point it stands on, in the same scheme the player sorts in, so
whoever is further south draws in front. Walk north past a trunk and the tree
covers you; walk south of it and you cover the tree. Without that the footprint
still lets you round the trunk and you simply stay painted on top of it, which
reads as the tree being a decal on the floor.

The cast shadow's tight pool is allowed to go darker than the wide spill rather
than sharing its ceiling. Where a trunk meets grass the two were only a tone
apart, and the tree read as pasted on top of the ground rather than standing in
it -- which is what it looked like in the game, and looked enough like a sorting
bug to be reported as one. It was not: counted over a screenshot, there were a
hundred and twenty-eight thousand bark pixels and not one pixel of grass inside
the wood. The ground stack tops out below z 0.2 and a tree sorts above 2.0, so
it cannot happen; what the eye was reading was the flat-cut foot against an
under-drawn contact shadow.

No tree stands in water. A tree on the shore of a hollow is worth having; one
in the middle of it has been dropped there, and the water is drawn over the
ground the roots are drawn on, so it does not even read as submerged. Flowers
and stones do not check yet -- water arrived after they did.

There are still no leaves. A trunk with boughs and no canopy is what stands in
the world today, which is honest about what the generator has so far.

## Stones

The earth's detail pass strews two-by-two pebbles, and those are texture: they
belong to the ground, they cannot be reached, and nothing about them invites a
click. `stone.rs` is the other thing -- a stone standing *on* the ground, as an
entity with a sprite, which is what lets the cursor ring it and the prompt name
it. An earlier attempt painted stone-shaped pixels into a ground tilemap
instead, and the result invited a click it could never answer.

Stones come in three sizes: cobbles, knee-high ones, and boulders. One size is a
texture with a repeat in it however many silhouettes it has, and size is also
what decides whether a stone is something you step over or something you walk
around. Which size a stone is comes from a weighted roll taken before the
silhouette is picked, so how often boulders turn up is a property of boulders
rather than of how many of them happen to be drawn.

The two larger sizes block. The footprint is an ellipse at the stone's foot and
well inside its outline, because a stone drawn leaning back over its own base
covers more screen than it occupies ground -- a footprint matching the drawing
holds the player at arm's length from a rock they can see they have not touched.
The push is out along the way they came in rather than along a surface normal,
which keeps the direction stable when they are near the middle: a stone that
throws you around itself is worse than one you can walk through.

Blocking itself lives in `solid.rs`, not here: "you cannot walk through that" is
a property of the world rather than of stones, and a trunk wants the same push
out that a boulder does. What is *not* shared is the footprint -- a stone's
comes from how far it reaches, a tree's from how thick its trunk is, and each
module works its own out and hands it over.

It resolves in `Effects` rather than `Movement`, where it belongs by rights.
Resolving before the movement it is resolving leaves the player a frame inside
the rock and pushes them out at the start of the next, which at a run is a pixel
and a half of shimmer against every boulder they lean on. The camera reads its
target a set earlier and so trails the correction by a frame, which its own
smoothing swallows -- it never steps to where the player is, only towards it.

Three things make an object sit on a surface that was generated separately from
it:

* **Angles, not circles.** Each drawing is a polygon of five to seven vertices
  at hashed radii, squashed, because a footprint that is a circle on the ground
  is an ellipse on the screen. Every cell of the atlas is the size of the
  largest boulder, since an atlas is a grid; a cobble drawn in the middle of one
  wastes the rest of it, and the whole sheet is tens of kilobytes either way. Rock fractures along planes; a round blob reads
  as a pebble in a stream.
* **Facets, not a gradient.** A pixel is lit by which way its bit of surface
  faces, against the same sun the ground's patch rims are lit by -- a test holds
  the two constants together. Pockmarks and cracks are each a step *down the
  stone's own palette* from the face they sit in, rather than a flat dark, and
  they keep off the lit face entirely: a plane needs somewhere clean to be a
  plane. Painted flat and everywhere, they read as ink on the stone and the
  whole thing turns to crumpled paper.
* **A shadow that belongs to the ground.** The one thing in the crate drawn with
  a soft alpha rather than as a cutout. Everywhere else a pixel belongs to one
  layer or another, but a cast shadow has to darken whatever it falls on, and
  what it falls on is generated: grass, dry grass, earth, moss. A fixed dark
  colour would be right over one and wrong over the rest.

The canvas measures rows downwards while the world measures y up, so the sun has
a second constant pointing the way the canvas reads. Drawing with the world's
vector directly lights every stone from underneath and throws its shadow back
towards the sun.

A stone can be pointed at and named but never taken, so the prompt never offers
the verb -- the same rule that keeps it from offering a flower that is out of
reach.

## The grass

The world is an endless grass field. It has no art on disk: the ground is three
greens, and the texture is what happens where two of them meet.

That border is the whole thing. Real pixel-art grass is broad areas of one green
edged with an irregular fringe of single-pixel vertical strokes. Dithering the
two colours together instead gives a smooth gradient, which reads as shading
rather than as ground.

The fringe is applied twice, once each way. Pushing the boundary only up and
down does nothing to an edge that already runs up and down, because it slides
along itself: patches come out fringed along their tops and bottoms and cut with
a knife down their sides. A second, weaker field turned ninety degrees roughens
those. Blades still read as blades because the vertical one is stronger.

At sixteen pixels a tile the pattern has to run between tiles rather than inside
one, so a green is chosen at every *corner* of the tile grid and a tile draws the
fringed boundaries between whatever its four corners say. Neighbours share two
corners, so their patterns line up and an area of one green grows to whatever
size the corner field gives it. Four corners with three greens each is
eighty-one tiles, which `tileset.rs` generates.

A tile carries all three greens, not two. An earlier version stored only pairs
and pulled the odd corner in when a tile spanned three, which is cheaper but
wrong: two tiles sharing that corner pulled it different ways, disagreed about
the colour along their shared edge, and left a razor-straight line down the
middle of a patch. A corner's green is now a property of the corner, so there is
nothing left to disagree about.

A corner's green is the sum of two decisions, both read at the corner so
everything stays continuous:

* Whether it is in shade, from a field that changes over tens of tiles. Shade
  gives dark against mid, open sun gives mid against light. The two share mid,
  so where shade meets sun they meet through a colour they both have.
* Whether it is one of the lighter flecks in the texture, from a field that
  changes every tile or so. This is the grain, and it is what stops tiles being
  flat blocks. How thickly a stretch of world is flecked at all comes from a
  third, slower field, so there are dense stretches and open ones rather than
  one uniform busyness everywhere.

That third field's range is deliberately narrow, and it is worth saying why. A
wider one gives genuinely open ground, which sounds better than it looks: a tile
only has texture where its corners disagree, so those stretches come out as flat
blocks of one colour. Putting detail back into them by lifting the odd blade
over the threshold was tried and looked like scratches on the ground, because a
stroke with no patch edge to belong to has nothing to be part of. Texture has to
come from the ground being genuinely mixed, so the ground is mixed everywhere
and "open" is a matter of degree.

Both fields are warped multi-octave noise rather than authored regions, because
noise is infinite, needs no storage, and gives the same answer on every machine,
which is what will let a server and a client agree on the ground without sending
it.

The three greens are sampled from the Resurrected RPG grass sheet, a free
itch.io pack. Only the colour values are used; no artwork from the pack is in
this repository. A second biome is three more colours, not another sheet.

## Footprints

Prints are not part of the ground, and the distinction is the same one the
streamer rests on. The terrain is a pure function of a world coordinate, so it
is the same on every machine. A print depends on who walked where and when, so
it lives above the ground as its own short-lived entity.

They are spaced by distance walked rather than by time, so a slower walk leaves
them closer together instead of the same trail spaced by frame rate, and each
takes the darkest tone of the surface it lands on. That colour is settled once,
when the print lands: the ground under it never changes, and asking the terrain
again every frame would be a noise field's worth of work per print per frame for
the same answer.

## Streaming

`world.rs` keeps a square ring of chunks loaded around the player and drops the
rest. Each chunk is one `TilemapChunk`, so a chunk is one draw call rather than
a thousand sprites. Chunk coordinates are the addressing scheme everything else
will key off, including network interest management later.

## Run

```sh
moon run rareicon:game-dev     # cargo run -p rareicon --features dev
cargo run -p rareicon          # from the workspace root, same without hot-reload
```

Run it through cargo. Bevy resolves the asset root from `CARGO_MANIFEST_DIR`
when cargo sets it, and falls back to the directory holding the executable, so a
binary run directly needs `assets/` beside it.

The `dev` feature turns on bevy's asset hot-reload and dynamic linking for
faster rebuilds. Do not build a release with it.

## Controls

| key | action |
| --- | --- |
| W A S D / arrows | move |
| shift | run |
| scroll wheel | zoom, 1x to 6x |
| space , . | play an action, step the action picker |
| E H C | cycle body, hair and clothes on the LPC rig |
| M | swap rigs -- says so when the LPC plugin is out of the app |
| C | the character window: what is worn, and what the character is |
| I | the bag |
| / | the controls list |
| escape | shut every window |
| R | draw or sheathe the weapon |
| F G H | slash, second slash, thrust -- weapon out |
| B | shield bash -- weapon out |
| Z X V | parry, evade, knockdown -- weapon out |
| space | jump -- weapon away |
| F3 | the ground readout |
| \\ tab [ ] | show the tuning overlay, pick a knob, nudge it |

Equipment moved out of the keyboard and into the bag, so the two keys that used
to cycle the hands and the outfit are gone. Parry moved off `C` because the
character window wanted it -- `ACTION_KEYS` in `manaseed.rs` says so where the
list is declared, which is where anyone about to add an action will look.

## The interface

One window system rather than a panel at a time. A panel says what it is called,
which key opens it and where it sits; the frame, the title bar, the close
button, dragging it about, the tooltip and keeping the world from being clicked
through it all belong to `Panel` and come for free. Adding a window is a
variant, a line in `Panel::ALL`, and a system that fills its body. `theme` holds
every colour and measurement and `widget` the pieces built from them, so a new
panel is in the house style by construction rather than by someone remembering
to match it. They open left to right in the order they are declared, so two at
once do not land on each other.

**Windows do not eat the world.** `harvest.rs` picks whatever the cursor is
over, and a panel drawn on top of a meadow is still a meadow underneath, so
`PointerOverUi` is set before anything reads the cursor and the world's own
pointer work sits it out. Without it, pointing at a square in the bag also
points at the flower behind it.

The **bag** is a grid of squares, the shape the genre settled on. Clicking one
puts its contents on; a square whose contents cannot go on with what is already
worn is drawn dimmed and says why, because the reason is worth seeing rather
than hiding. It also owns the item picture, since it is the panel with the most
of them: an icon is the garment's own sheet -- the south-facing standing frame,
cut from the page by the same atlas the character is drawn with -- so there is
no icon to author and none to keep in step. What it costs is that the picture is
the garment hanging in the air where a body would be, which reads as paper-doll
art rather than as an inventory icon.

The **character** window is two halves, and the division is not cosmetic. The
slots above are equipment: six paper-doll layers a player may fill, empty and
change while playing. The rows below are appearance -- the body and the hair,
drawn every frame and impossible to take off -- which in a finished game is the
creation screen and is here so the art can be seen.

`F3` toggles a corner readout of the ground under the player's feet. It is a
development aid rather than part of the game: the world is generated from a
stack of noise fields, and the only way to talk about what any of them is doing
is to stand on it, so this puts a name to what is underfoot and the numbers
behind it. With it on, "the shore is too straight here" comes with a tile to go
and look at.

## Character art

Two systems are written, and the Mana Seed one is what draws. The LPC plugin
is out of the app while the Character Base is being evaluated -- see the note
in `main.rs`, which is one line to undo.

**LPC** (`crates/lpc`, `character.rs`) is the Universal LPC Spritesheet
Character Generator: 17 animations, four drawn directions, palette-swapped from
indexed sheets, and a pack built offline by `lpc-ingest` from an upstream
checkout. Its figure is 47 pixels tall against a 16 pixel tile. Its weakness is
coverage -- art exists per garment per animation, so a run reaches 100% of heads
but 35% of torsos, and anything with no art for an animation either borrows the
walk or is hidden.

**Mana Seed Character Base** (`crates/manaseed`, `manaseed.rs`) is what draws.
Every sheet is the same 8x8 grid
of 64x64 cells, identical for every garment, so coverage cannot vary and
nothing can be left half-dressed. There is no pack and no ingest: the filename
is the manifest, and bevy reads the pngs directly. Its figure is 29 pixels,
under two tiles rather than three. All four directions are drawn -- the west
row is an exact pixel mirror of the east row, done upstream -- so nothing is
flipped at runtime.

Animations are split across *pages*, each a 512x512 png, and a paper-doll layer
must come from the same page as the body it dresses. `manaseed::base::layout`
maps an animation to a page, a half and a run of columns; the facing picks the
row.

A weapon and an off-hand are paper-doll layers like any garment (`6tla`,
`7tlb`), so equipping a sword is as much work as putting on a hat. `1` and `2`
cycle the two hands, each wrapping back round to empty; the main hand decides
the stance and so which combat pages are drawn, and the off hand is only
offered what the main hand can animate beside, since both have to come off the
same pages.

The draw order is ten deep rather than eight, because a cloak draws in two
places at once -- `2clo` over the body and `0bot` behind the whole figure --
and upstream gave the second one the same digit as the body. So the digit in a
filename does not identify a layer on its own, and `manaseed::base::sheet`
keeps the digits in a table beside the draw order.

### Colour

Upstream ships a recolour as a whole sheet, so `pfpn_v01` and `pfpn_v03` are
the same pixels in two palettes. That is most of the vendored library: 2092 of
the files differ from another file only in colour, and it means two characters
in different colours share no texture at all. One dressed, armed character
holds 54 sheets resident at 512x512 RGBA, which is 57 MB.

`manaseed::base::palette` is what fixes that. For each item it carries the
colours a recolour replaces and one ramp per variant, so a single sheet can be
drawn in every colour upstream painted it and the variant becomes a uniform
rather than a file. Drawn that way the library is 304 files and 3.7 MB, and two
players in different colours share one texture set.

The table was read off the art rather than from a guide, because upstream ships
none for this -- their `sprites.pal` has no delimiters marking where one ramp
ends, and is not even a superset: 71 of the 258 colours in the art are missing
from it. Every variant of a garment has a byte-identical alpha mask, so two
sheets can be walked together and each colour of one paired with the colour
that replaced it.

Two things that look like details and are not:

*Order within a ramp is the pixel pairing, not brightness.* A blacksmith apron
has nine varying colours because it is three ramps interleaved, and recolouring
reshuffles which of them is lightest. Sorting by luminance pairs the wrong
colours together, which is also why one item's ramp cannot be put on another:
telling a skin ramp from a trim ramp would need segmenting, and nothing does
that yet. So the scope is "any item, in any colour upstream painted *that*
item".

*Twenty-two sheets of 1713 disagree with their own item*, by one to four
colours -- the sword pack's bodies for skins 9 and 10 use a marginally
different skin ramp than the base pack's, and so on. The table takes the
reading most of an item's pages agree on, so drawing through it paints one ramp
everywhere and quietly normalises them. One of the twenty-two is not a palette
difference at all: the farmer's trousers carry a stray opaque pixel in `v01` on
page 2 that their other four colours do not, and painting all five from that
texture hands them the pixel too. `the_table_matches_the_art` repaints every
sheet in the library through the table and asserts the disagreeing set is
exactly those twenty-two, so an upstream correction shows up as a failure
rather than a surprise. It is `#[ignore]`d for speed; `the_table_repaints_the_art` does one
page of every item on each run.

Not every outfit can hold every weapon. Only the peasant farmer and forester
sets bought their combat add-ons, so only those two are drawn on the weapon
pages; the alchemist's coat, the angler's pants and the rest stop at the six
movement and working pages. Those outfits are never offered a weapon, and
changing into one puts down whatever was in hand. There is no fallback here on
purpose -- a layer with no sheet for a page is simply not drawn, so the
alternative to empty hands is a bare body holding a bow.

### Walking with the weapon out

Mostly you cannot, and that is the art rather than a choice. Drawing a sword
puts the character into a shuffle -- upstream's own note is "a relatively slow
shuffle (no running or jumping with weapon drawn)". Page 1 *does* ship weapon
layers for the sword pack, but they are the blade slung across the back, not
held: the depth table for that page reads inverted against every other one,
behind the body facing the viewer and in front facing away, which is exactly
right for something worn on a back.

The exception is a polearm. Pages `p1B` and `p1C` are the movement page
redrawn with a long weapon carried across the body, and the spear pack ships
its `6tla` layer for `p1B` -- so a spear, a pike or a halberd walks, runs and
jumps with the shaft in hand. `p1C` carries a two-handed tool over the
shoulder, which is what the felling axe uses. Upstream files both under
"optional files (unsupported)" and ships no layer-order guide for them, so
their depth table was read off the art by eye rather than sampled: the shaft
passes behind the body seen from front or back, and in front seen from the
side. What they
need that clothes do not is to sort *in front of or behind* the character, per
frame: a sword is behind through most of a slash and in front for part of it,
and which part depends on the facing. There is no rule in it, so
`manaseed::base::sheet` carries the tables. Upstream ships them as six
colour-coded pictures, which were read out by sampling each cell's background
rather than transcribed by eye.

One thing in that area is *not* from the guides: which of the weapon and the
off-hand draws nearer when both land on the same side. Upstream marks it with
glyphs drawn over the pictures, which colour sampling cannot see, so the code
takes the common case -- off-hand behind weapon -- and says so.

**Mana Seed Farmer Sprite System** (`crates/manaseed::farmer`) was the first
trial and is retired. It has no combat at all in its free sample, and draws
three directions to the Character Base's four. The layout table is kept because
it was transcribed by eye from a picture and that is not cheaply redone.

The rig draws at **1x** -- the art at the size it was drawn, with the
character's pixels the same size as the ground's. Whole multiples only: 1.5x
samples two source pixels into three screen ones and the edges crawl.

2x was on a key while the scale question was open. Mana Seed's figure is 29
pixels where LPC's is 47, and the flora was drawn against LPC, so at 1x the
flowers stand 0.39 to 0.77 of the character's height; at 2x they fall to
0.20-0.39, but the character's pixels become twice the size of the ground's and
no amount of camera zoom fixes that, because zoom scales both equally.

The other way out -- leaving the character at 1x and bringing the flora down --
was considered and rejected. Stems of 8/7/9/7/6 in place of 12/10/14/13/8 would
put the flowers at a 0.44 median against a 28 pixel figure, and it looks free
because `flora.rs` draws the head at `stalk.top()`, so the petal geometry never
learns how long the stem is.

It is not free. Stem height is the seed for everything that varies between one
plant and the next: the variant swings it by three either way, branch forks are
placed at `height * 2 / 5`, and leaves spring from their own fractions of it.
Compress the stem and all of that collapses towards the base -- at a clover
stem of 6 the height range is 3 to 9, and at 3 both shoots clamp to the same
point, which is the candelabra `draw_branches` is written to avoid. The cost is
not detail in the flower, it is variety across the meadow, which is what the
module exists to produce.

Worth knowing if it is ever reopened: `stone.rs` is on the same hook, its
`reach` values of 6.2/9.4/13.0 being "knee-high" and "boulders" against an LPC
figure.

Only the free demo is vendored, and it is complete for what it covers: page 1
(stand, walk, run, push, pull, jump) at 64 of 64 real cells, all three pages of
the sword-and-shield pack, and the two outfits compatible with every combat
animation. No silhouette placeholders. What it cannot show is the paid pages:
farming, fishing, mining, smithing, bow and spear.

Coverage is the sharpest contrast with LPC. LPC's run reaches 100% of heads and
35% of torsos, and 0% of tools, which is what forced the walk-borrowing
fallback and the lean offsets in `character.rs`. Every Mana Seed sheet occupies
the same cells as every other, so `manaseed.rs` asks for an animation and gets
it, with no fallback path at all.

## Online and offline

The client runs the same game two ways. Alone, it simulates everything itself.
Against a server, the server owns the answers and this end predicts them and
draws them. That is the only difference there should be: who is directing the
data flow. The rules themselves are the same rules.

They are not, yet, everywhere. The movement rule is the clearest case:

| | alone | against a server |
| --- | --- | --- |
| system | `actor::player::apply_velocity`, in `Update` | `mmorpg_net::dim2::walk`, in `FixedUpdate` |
| moves | `Transform` | `Position` |
| stopped by | `actor::solid` — the terrain, gates, and the `Solids` index of scenery ellipses | `rareicon_world::height::slide`, `gates::clear_of_mounds`, `props::clear_of_props` |

Two implementations of one question, and they answer it differently. That is
not a tidiness complaint: everything the online half does not collide with is
something bodies walk through online and not offline. The gate's mound was
traced in this crate, so for a long time the server had never heard of it and
walked companions straight through the rock. Allies still cross cliffs that
stop the player alone, for the same reason and in the same way.

### Where a decision belongs

The rule is that a decision exists once, in a crate both ends link.

- **`crates/rareicon_world`** — world data and the rules over it: terrain
  height, the gates and their footprint, the line a party walks in. No
  lightyear, and the game links it unconditionally, so both halves can see it.
  This is the shared home by default.
- **`crates/mmorpg_net`** — the protocol, and rules that need lightyear's
  types. **Optional, behind the `net` feature**, so the offline half of this
  crate cannot see it at all. A table put here to be shared gets copied
  instead, which is exactly how `FORMATION` came to exist twice with a comment
  on each copy saying the other had to agree with it.
- **This crate** — rigs, art, camera, input bindings, and `Gait` as a request.
  Client-only by nature; the server has no sprite sheet.

The packaging is the thing to understand. Rules cannot move *into*
`mmorpg_net` to be shared, because the offline build does not have it. They
have to move *below* it.

### What is still doubled

In rough order of what it costs:

1. **Solids.** A tree's and a stone's foot are shared — `props::trunk_half`,
   `stone_half`, and `props::clear_of_props` over them — and every body the
   server walks is kept off them, with each end saying what has been felled and
   mined through `props::Taken`. Offline still resolves the player against its
   own `Solids` index of the same ellipses, which also holds what only this
   crate places (a cast rock, a minion's crowd); folding that index into the
   shared rule is what is left.
2. **Movement.** One walk rule for both ends, with the offline half filling the
   same intent the server reads. It needs `PlayerInput` decoupled from
   lightyear, and it moves the offline game from `Transform`-in-`Update` to
   `Position`-in-`FixedUpdate`, which the rig, the camera and a good many tests
   are written against. A real piece of work rather than a cleanup — and the
   one that pays for itself, because afterwards there is no second
   implementation left to drift.
3. **Followers.** `actor::duty` walks a line here; `heel` and `labour` walk it
   on the server. They share the formation and the two marks now, but not the
   deciding. Hardest, and least urgent while the two agree.

### Why it is worth doing

Every defect in this area presents somewhere else. A follower that clips
through a gate reads as a collision bug; it was a table only one end had. A
companion drawn walking while it sprints reads as an animation bug; it was a
gait decided in two places. The cost of the seam is not that the code is
duplicated, it is that a change to one half is silently a change to only half
the game.

## Credits

**Universal LPC Spritesheet Character Generator** --
<https://github.com/liberatedpixelcup/Universal-LPC-Spritesheet-Character-Generator>.
Contributed by many artists under CC-BY-SA and GPL terms; the per-asset credits
upstream ships are carried through into `CREDITS.md` by the ingest. The pack
itself is built rather than committed, so it is not in this repository.

**Mana Seed** by Seliel the Shaper -- <https://seliel-the-shaper.itch.io/>.
Two products, both vendored as their free demos under `assets/manaseed/`, which
upstream states may be used commercially: the Character Base under `base/` and
the Farmer Sprite System under `farmer/`. Neither paid asset is vendored. See
`assets/manaseed/CREDITS.txt`.

**Resurrected RPG** grass sheet, a free itch.io pack. Only three colour values
are used; no artwork from it is in this repository.

**Lora** by The Lora Project Authors and **Playfair Display** by The Playfair
Display Project Authors, both under the SIL Open Font License 1.1 -- see
`src/ui/fonts/`.

The start menu's Credits page now carries these in game, from `src/credits.rs`;
this list stays the human-readable record, and a test fails if a set named here
in bold is missing there. Its Relics group is empty until the relic registry
exists to fill it with each catalog icon's artist and licence.

## Next

The shared game crates under `crates/` (`bevy_items`, `bevy_inventory`,
`bevy_npc`, `bevy_quests`, `bevy_chat`, `mmorpg_net`, ...) are the intended
building blocks, and `bevy_mapdb` is where authored zones will come from. When
they land they replace `terrain.rs`, not the streamer, which only ever deals in
chunk coordinates. Note that `bevy_player` and `bevy_cam` are Avian3D and
isometric-3D crates, so they are not used here.
