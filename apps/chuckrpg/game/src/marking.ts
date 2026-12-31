import type { Spot } from './dungeon';
import { spot, type Lens, type Mark } from './map';
import type { Sign } from './signs';

/** What is to be on the map, those that matter most first. */
export interface Shows extends Spot {
	sign: Sign;
	name?: string;
	/** Those of a kind that lie together are one sign, and how many there are. */
	herds?: boolean;
	/** It is never put anywhere but where it is. */
	stays?: boolean;
}
export interface Name {
	x: number;
	y: number;
	text: string;
}
interface Box {
	x: number;
	y: number;
	w: number;
	h: number;
}

/** How much room a sign takes up and how near those of a kind are one, in pixels. */
const ROOM = 20;
const HERD = 26;
/** Where else a sign may go, nearest first: how far off, and in how many ways. */
const ASIDE = [[ROOM + 1, 8], [ROOM * 2 + 1, 12]].flatMap(([far, ways]) => Array.from({ length: ways }, (_, i) => [Math.sin((i / ways) * Math.PI * 2) * far, -Math.cos((i / ways) * Math.PI * 2) * far] as const));
/** How wide a letter is, one of Japanese, and how high a line, in pixels, and how far off the edge a name is left out. */
const LETTER = 7;
const BROAD = 12;
const LINE = 14;
const RIM = 14;

const over = (a: Box, b: Box) => Math.abs(a.x - b.x) < (a.w + b.w) / 2 && Math.abs(a.y - b.y) < (a.h + b.h) / 2;

/** Where each sign and name goes on a picture so large, so that none lies over another or over `you`; `kept` is what is free of names. */
export function arrange(shows: readonly Shows[], lens: Lens, width: number, height: number, kept: readonly Box[] = [], you?: Spot): { marks: Mark[]; names: Name[] } {
	const me = you && spot(lens, you, width, height);
	const put: { of: Shows; mark: Mark; many: number }[] = [];
	for (const of of shows) {
		const { x, y } = spot(lens, of, width, height);
		if (x < -ROOM || y < -ROOM || x > width + ROOM || y > height + ROOM) continue;
		const herd = of.herds && put.find((p) => p.of.sign === of.sign && Math.hypot(p.mark.fromX - x, p.mark.fromY - y) < HERD);
		if (herd) {
			herd.many++;
			continue;
		}
		const free = (dx: number, dy: number) => [...put.map((p) => p.mark), ...(me ? [me] : [])].every((m) => Math.abs(m.x - x - dx) >= ROOM || Math.abs(m.y - y - dy) >= ROOM);
		const [dx, dy] = of.stays || free(0, 0) ? [0, 0] : (ASIDE.find(([dx, dy]) => free(dx, dy)) ?? [0, 0]);
		put.push({ of, mark: { sign: of.sign, x: x + dx, y: y + dy, fromX: x, fromY: y }, many: 1 });
	}
	const taken: Box[] = [...kept, ...[...put.map((p) => p.mark), ...(me ? [me] : [])].map(({ x, y }) => ({ x, y, w: ROOM - 2, h: ROOM - 2 }))];
	const names: Name[] = [];
	for (const { of, mark: { x, y }, many } of put) {
		if (many > 1) names.push({ x: Math.round(x + 11), y: Math.round(y + 11), text: String(many) });
		if (!of.name) continue;
		const w = [...of.name].reduce((n, c) => n + (c >= '\u2e80' ? BROAD : LETTER), 0);
		for (const [dx, dy] of [[0, 18], [0, -18], [ROOM / 2 + 4 + w / 2, 0], [-ROOM / 2 - 4 - w / 2, 0]]) {
			const box = { x: x + dx, y: y + dy, w, h: LINE };
			if (box.x - w / 2 < RIM || box.x + w / 2 > width - RIM || box.y < RIM + LINE / 2 || box.y > height - RIM - LINE / 2 || taken.some((t) => over(t, box))) continue;
			taken.push(box);
			names.push({ x: Math.round(box.x), y: Math.round(box.y + 5), text: of.name });
			break;
		}
	}
	return { marks: put.map((p) => p.mark), names };
}
