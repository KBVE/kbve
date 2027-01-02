# @kbve/laser

Put [Phaser](https://phaser.io) games and [React Three Fiber](https://r3f.docs.pmnd.rs)
scenes in a React app, with an event bus between them and the game code both tend
to need.

```bash
npm install @kbve/laser react react-dom
```

Then add what the entries you import need:

| Entry                | What is in it                                                                          | Also install                                   |
| -------------------- | -------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `@kbve/laser`        | Event bus, reconnecting socket, paths on a tile grid, quadtree, seeded random numbers  | `bitecs`, `fastnoise-lite`                     |
| `@kbve/laser/phaser` | `PhaserGame`, hooks, joystick, sprite pools and effects                                | `phaser`, `@phaserjs/rapier-connector`         |
| `@kbve/laser/r3f`    | `Stage`, `useGameLoop` and parallax shaders                                            | `three`, `@react-three/fiber`, `@react-three/drei` |
| `@kbve/laser/ecs`    | [bitECS](https://github.com/NateTheGreatt/bitECS) with shared components and a store   | `bitecs`                                       |
| `@kbve/laser/mecs`   | An entity world in shared memory, for workers                                          |                                                |

## A Phaser game

Keep `config` outside the component, or in `useMemo`.

```tsx
import Phaser from 'phaser';
import { PhaserGame } from '@kbve/laser/phaser';

class Hello extends Phaser.Scene {
	create() {
		this.add.text(20, 20, 'Hello');
	}
}

const config = { width: 640, height: 360, scenes: [Hello] };

export function Game() {
	return <PhaserGame config={config} onReady={(game) => console.log(game.isBooted)} />;
}
```

Components inside `<PhaserGame>` can call `usePhaserGame()` for the game and
`usePhaserEvent(name, handler, scene?)` to listen to it.

## A 3D scene

```tsx
import { useRef } from 'react';
import type { Mesh } from 'three';
import { Stage, useGameLoop } from '@kbve/laser/r3f';

function Cube() {
	const mesh = useRef<Mesh>(null);
	useGameLoop((delta) => {
		if (mesh.current) mesh.current.rotation.y += delta;
	});
	return (
		<mesh ref={mesh}>
			<boxGeometry />
			<meshStandardMaterial color="orange" />
		</mesh>
	);
}

export const Scene = () => (
	<Stage>
		<Cube />
	</Stage>
);
```

## Events

`laserEvents` is shared by the whole page. Make your own `LaserEventBus` to type
your own events.

```ts
import { laserEvents, LaserEventBus } from '@kbve/laser';

const stop = laserEvents.on('notification', ({ title }) => console.log(title));
laserEvents.emit('notification', { title: 'Level up', message: 'You reached level 2' });
stop();

const score = new LaserEventBus<{ scored: number }>();
score.on('scored', (points) => console.log(points));
```

## Helpers

```ts
import { findTilePath, ReconnectingSocket } from '@kbve/laser';

const walls = new Set(['1,0', '1,1']);
const path = findTilePath({ x: 0, y: 0 }, { x: 2, y: 0 }, (x, y) => walls.has(`${x},${y}`));
console.log(path.length);

const socket = new ReconnectingSocket(
	{ url: 'wss://example.com/game' },
	{ onMessage: (event) => console.log(event.data) },
);
socket.connect();
```

`GameClient` and `RealmChatClient` speak the protocols of KBVE's own servers.

## Help

[Discord](https://kbve.com/discord/) · [Issues](https://github.com/KBVE/kbve/issues)

## License

MIT
