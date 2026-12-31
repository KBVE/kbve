import { strata } from './strata';
import { DETAILS, KINDS, SHADE, shape, type Shape } from './tree';
import { BRANCHES, LOGS, branch, log } from './logs';
import { below, boulders, branches, crowns, land, logs, planted, span, type Boulder, type Piece, type Tree } from './valley';

/** What comes of it: a piece of ground, the trees, how one kind is drawn at one detail, or that it is done. */
export type Made = { piece: Piece } | { trees: Tree[]; logs: Tree[]; crowns: Uint8Array } | { boulders: Boulder[] } | { kind: number; detail: number; shape: Shape } | null;
/** Where the ground is to be laid about again, once all of it is. */
export type Again = { x: number; z: number };

const post = (made: Made, arrays: { buffer: ArrayBufferLike }[] = []) => postMessage(made, { transfer: arrays.map((a) => a.buffer) as ArrayBuffer[] });

/** Works out the valley's ground and what grows there away from the thread that draws. */
export function* works(at: Again = { x: 0, z: 0 }, kinds = true): Generator<[Made, { buffer: ArrayBufferLike }[]]> {
	for (const piece of land(at)) yield [{ piece }, [piece.position, piece.normal, piece.kind, piece.wood]];
	const lit = (t: Tree) => {
		const [from, to] = span(t.x, t.y + 5 * t.size, t.z);
		return { ...t, from, to };
	};
	const trees = planted(at).map(lit);
	const fallen = [...boulders(at), ...strata(at)].map((b) => {
		const [from, to] = span(b.x, b.y + b.r * b.tall, b.z);
		return { ...b, from, to, sunk: below(b.x, b.z) };
	});
	yield [{ boulders: fallen }, []];
	const wide = KINDS.map((k) => (k.dead ? 1.2 : shape(k, DETAILS[0]).position.reduce((most, v, i) => (i % 3 === 1 ? most : Math.max(most, Math.abs(v))), 0)));
	const over = crowns(wide, trees, at);
	yield [{ trees, logs: [...logs(at), ...branches(at)].map(lit), crowns: over }, [over]];
	if (kinds)
		for (const [kind, k] of [...KINDS, ...LOGS, ...BRANCHES].entries())
			for (let detail = 0; detail <= DETAILS.length; detail++) {
				const made = 'build' in k ? shape(k, DETAILS[detail] ?? SHADE) : 'length' in k ? branch(k, !detail) : log(k, !detail);
				yield [{ kind, detail, shape: made }, [made.position, made.normal, made.lie, made.grain, made.index, ...(made.bough ? [made.bough] : [])]];
			}
	yield [null, []];
}

if (typeof window === 'undefined' && typeof postMessage === 'function') {
	for (const [made, arrays] of works()) post(made, arrays);
	onmessage = ({ data }: MessageEvent<Again>) => {
		for (const [made, arrays] of works(data, false)) post(made, arrays);
	};
}
