import { Mesh, Vector3 } from 'three';
import { Tags } from '../crypt';
import { CELL, SPAN, type Spot } from '../dungeon';
import { Enemy, Side, bodies, type Game, type System } from '../game';
import { stairs } from '../stairs';

/** How near a line is made, how far off it can be heard, and how high over it nobody touches it, in metres. */
const ABOUT = 22;
const CARRIES = 16;
const OVER = 1.2;
/** How near stairs that go down to a cave the draught from there is felt, in metres, and how far over it holds a tag, in radians. */
const DRAUGHT = 15;
const LEANS = 0.5;
/** Further than this in a frame nobody walked, in metres. */
const JUMP = 1;

/** The name tags of the dead: whoever walks through a line has it rattle, and those who hear the player or their company do it come to look at its far end. */
export function tags(game: Game): System {
	const { chambers, feet, stuff, warren } = game;
	const lines = new Map<string, { tags: Tags; mesh: Mesh }>();
	const was = new Map<object, Spot>();

	const pull = (a: Spot, b: Spot): number => {
		const at = { x: (a.x + b.x) / 2, z: (a.z + b.z) / 2 };
		for (const s of stairs(warren.seed, Math.floor(at.x / SPAN), Math.floor(at.z / SPAN))) {
			const to = { x: (s.x + 0.5) * CELL - at.x, z: (s.z - 0.5) * CELL - at.z };
			const far = Math.hypot(to.x, to.z);
			if (!warren.fails(s.x, s.z - 1) || far > DRAUGHT) continue;
			// Across the line is the only way they can lean, and up is the axis they turn about crossed with that.
			const side = (to.x * -(b.z - a.z) + to.z * (b.x - a.x)) / Math.hypot(b.x - a.x, b.z - a.z) / far;
			return -side * LEANS * (1 - far / DRAUGHT / 2);
		}
		return 0;
	};

	return (dt) => {
		const near = warren.near(feet, ABOUT).flatMap(({ bx, bz }) => warren.block(bx, bz).wires ?? []);
		for (const [id, { tags, mesh }] of lines)
			if (!near.some((w) => w.id === id)) {
				chambers.group.remove(mesh);
				tags.geometry.dispose();
				lines.delete(id);
			}
		const fresh = near.find((w) => !lines.has(w.id));
		if (fresh) {
			const made = new Tags(fresh, pull(fresh.a, fresh.b));
			const mesh = new Mesh(made.geometry, stuff);
			lines.set(fresh.id, { tags: made, mesh });
			chambers.group.add(mesh);
		}
		const walk = (who: object, at: Spot & { y: number }, heard: boolean) => {
			const from = was.get(who);
			was.set(who, { x: at.x, z: at.z });
			if (!from || Math.hypot(at.x - from.x, at.z - from.z) > JUMP || at.y > OVER) return;
			for (const { tags } of lines.values()) {
				const met = tags.met(from, at);
				if (met === null) continue;
				const { a, b } = tags.wire;
				tags.strike(met, Math.sign((at.x - from.x) * (b.z - a.z) - (at.z - from.z) * (b.x - a.x)) || 1);
				const far = met > tags.long / 2 ? a : b;
				if (heard) game.fray?.rumour(new Vector3(far.x, at.y, far.z), CARRIES);
			}
		};
		walk(feet, feet, true);
		const all = bodies(game).filter((e) => !Enemy[e].fallen);
		for (const e of all) walk(Enemy[e], Enemy[e].at, Side[e] === 'ally');
		if (was.size > 40) for (const who of was.keys()) if (who !== feet && !all.some((e) => Enemy[e] === who)) was.delete(who);
		for (const { tags } of lines.values()) tags.update(dt);
	};
}
