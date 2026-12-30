# Loading-screen marks

Three wordmarks, served from this origin and nowhere else.

`/play/` is the one page on the site under `COEP: require-corp`, which blocks
every cross-origin subresource that does not opt in with CORP. A logo pulled
from a CDN or from the project's own site would be exactly that: the loading
screen would lose its art on the page whose headers are strictest, and only
there. So the files are vendored, and they stay vendored.

| File        | Where it came from                                     |
| ----------- | ------------------------------------------------------ |
| `bevy.svg`  | `bevy.org/assets/bevy_logo_dark.svg`                   |
| `godot.svg` | `godotengine.org/assets/press/logo_large_color_dark.svg` |
| `kbve.svg`  | `services/cdn/assets/readme/logo.svg` in this repo      |

Godot is here because the sprite work is checked in it, even though the shipped
client is bevy.

All three are run through `svgo --multipass` on the way in -- the upstream files
carry editor metadata worth about half their weight. Re-minify after replacing
one, and check it still draws: `npx svgo -f . -o . --multipass`.

The upstream marks are used under each project's brand guidelines, unmodified
apart from that minification. Replacing one means taking the current file from
the source above, not editing the one here.
