# RentEarth

    web/        rentearth.com: an Astro site and the axum that serves it
    captures/   the pictures of the game the site shows

    game/       the game, on Bevy
    bake/       the scripts that make its art out of the packs it comes from

The game's art is under `game/assets` as Git LFS pointers. The files themselves
are on git.kbve.com and need a login: the packs they come from let a game ship
them but not a public repository. `./kbve.sh -lfs rentearth` fetches them. A
checkout with only the pointers builds and passes its tests, but there is little
to see.
