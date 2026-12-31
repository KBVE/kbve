# Old robot

`old_robot.glb` is "Old and damaged rigged robot", a free model from CGTrader
(https://www.cgtrader.com/free-3d-models/character/sci-fi-character/old-and-damaged-rigged-robot).
CGTrader's free models come under its Royalty Free License
(https://www.cgtrader.com/pages/terms-and-conditions) unless the listing says
otherwise; the listing's own wording and its author were not confirmed when
it was baked.

The download (`rigged_robot.blend` and `Robot textures/`) is kept out of git:
put it in `source/robots/old_robot/` and run `bake/robot.sh`, which bakes this
folder: one mesh cut to 60k triangles on four bones (Base, WheelLeft,
WheelRight, Head; the pack's one Tyre bone split down the middle), 1.15 m
tall, face to -Z, maps at most 1K with roughness and metal packed and
the height maps left out. The pack's 25 LCD expressions were an image
sequence (`Face_1.png`...) outside the .blend and not in the download; the
faces the game shows are drawn by `game/src/actors/robot/look.wesl`.
