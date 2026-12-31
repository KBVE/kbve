# Published art

`assets.pak` is the game's packed art at the version `../assets.toml` names, the one
players have. It is a Git LFS pointer: the file is on git.kbve.com and needs a
login, because the sheets in it are licensed for the game and not for a public
repository. `./kbve.sh -lfs rareicon` fetches it.

A build of your own from the sheets goes to `../assets.pak`, which Git ignores. To
publish new art, copy it here and raise the version in `../assets.toml`.
