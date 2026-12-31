import { Vector3 } from 'three';
import { catalogue } from './catalogue';
import { place } from './folk';
import { ROOM, goods, settled } from './household';
import PLANS from './houses.json';
import { plain } from './trinkets';
import { HAMLET, floor } from './valley';

export type Bench = 'hearth' | 'quern' | 'physick';
/** Somewhere to work: the middle of the fire, or the foot of what stands on a table, with the way that table's front looks. */
export interface Station {
	kind: Bench;
	/** The house's place in `HAMLET`. */
	house: number;
	at: Vector3;
	yaw: number;
}

/** How far off the middle of a fire or a bench a look may pass and still be at it, in metres. */
export const WIDE: Record<Bench, number> = { hearth: 0.55, quern: 0.26, physick: 0.34 };

/** What stands on a table of a house: which of its goods that is, and how far along it and across, in metres. */
const TOPS: readonly { kind: Bench; house: string; on: number; along: number; across: number; turn: number }[] = [
	{ kind: 'quern', house: 'inn', on: 29, along: 0.42, across: 0, turn: Math.PI },
	{ kind: 'physick', house: 'merchants_house_half_timber_a', on: 2, along: 0.3, across: 0, turn: Math.PI },
];

let made: Station[] | null = null;
/** Every fire that can be cooked at in the village's houses, the quern at the inn, and the physick table at the merchant's. */
export function stations(): Station[] {
	if (made) return made;
	made = [];
	for (const { at: house, things } of catalogue().values()) {
		const all = [...things.values()];
		const wood = all.filter((t) => plain(t.name) === 'firewood');
		const by = wood.length ? wood : all.filter((t) => plain(t.name) === 'cooking_frame');
		if (!by.length) continue;
		const mid = (k: 0 | 2) => (Math.min(...by.map((t) => t.min[k])) + Math.max(...by.map((t) => t.max[k]))) / 2;
		const on = place(house, mid(0), mid(2));
		made.push({ kind: 'hearth', house, at: new Vector3(on.x, floor(house) + Math.min(...by.map((t) => t.min[1])) + 0.06, on.z), yaw: HAMLET[house].yaw });
	}
	for (const { kind, house: name, on, along, across, turn } of TOPS)
		HAMLET.forEach(({ house, yaw }, i) => {
			const g = house === name ? settled(goods(PLANS[house]))[on] : null;
			const room = g && ROOM[g[0]];
			if (!g || !room) return;
			const [c, s] = [Math.cos(g[4]), Math.sin(g[4])];
			const at = place(i, g[1] + along * c + across * s, g[3] - along * s + across * c);
			made!.push({ kind, house: i, at: new Vector3(at.x, floor(i) + g[2] + room.h, at.z), yaw: yaw + g[4] + turn });
		});
	return made;
}

/** The nearest one a look from `eye` comes to within `reach` metres. */
export function faced(all: readonly Station[], eye: Vector3, look: Vector3, reach: number): Station | null {
	let [best, least]: [Station | null, number] = [null, reach];
	for (const s of all) {
		const to = s.at.clone().setY(s.at.y + 0.12).sub(eye);
		const along = to.dot(look);
		const far = to.length();
		if (along <= 0 || far >= least || to.addScaledVector(look, -along).length() > WIDE[s.kind]) continue;
		[best, least] = [s, far];
	}
	return best;
}
