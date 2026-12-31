// A canvas pack worn on the back, its leather flap and the two straps over the shoulders, made to fit her body as the armour is.

/** Its size and where it sits, in metres: how far below the neck its top is, and how far off the back. */
const PACK = { width: 0.3, height: 0.42, depth: 0.15, round: 0.04, below: 0.06, off: 0.012 };
/** How far down the back the flap comes over it, and how thick the leather of the flap and straps is. */
const FLAP = { down: 0.15, thick: 0.008 };
/** Each strap: how far from the spine it leaves the pack, how wide it is, and how far off the skin it lies. */
const STRAP = { from: 0.075, wide: 0.045, off: 0.01 };
/** How many corners along a side of each face of the pack, and along a strap. */
const STEPS = 8;
const ALONG = 40;
/** How many of the skin's corners nearest a point give it its weights and the skin under a strap. */
const NEAREST = 8;

const sub = (a, b) => a.map((v, i) => v - b[i]);
const add = (a, b) => a.map((v, i) => v + b[i]);
const scale = (a, k) => a.map((v) => v * k);
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const unit = (a) => scale(a, 1 / (Math.hypot(...a) || 1));

/**
 * The pack as two parts, canvas (slot 0) and leather (slot 1), in the bind's space, facing +z with y up: `skin` is her body's
 * corners, `bones` their names, `neck` where her neck starts, `metre` a metre in the bind's units, `loose` the bones it is not hung from.
 * Each corner has the way it is lifted over what is worn under it: the pack straight back, a strap off the body.
 */
export function backpack({ skin, bones, neck, metre, loose }) {
	const m = (v) => v * metre;
	const kept = [];
	for (let i = 0; i < skin.position.length / 3; i++) {
		const on = [0, 1, 2, 3].map((k) => [skin.joints[i * 4 + k], skin.weights[i * 4 + k]]).filter(([, w]) => w > 0);
		if (on.some(([b, w]) => w > 0.3 && loose.test(bones[b]))) continue;
		kept.push({ at: [skin.position[i * 3], skin.position[i * 3 + 1], skin.position[i * 3 + 2]], normal: skin.normal ? [skin.normal[i * 3], skin.normal[i * 3 + 1], skin.normal[i * 3 + 2]] : null, on });
	}
	const nearest = (p) =>
		kept
			.map((q) => [Math.hypot(...sub(q.at, p)), q])
			.sort((a, b) => a[0] - b[0])
			.slice(0, NEAREST)
			.map(([, q]) => q);
	const weigh = (p) => {
		const sum = new Map();
		for (const q of nearest(p)) for (const [b, w] of q.on) sum.set(b, (sum.get(b) ?? 0) + w);
		const top = [...sum].sort((a, b) => b[1] - a[1]).slice(0, 4);
		const all = top.reduce((n, [, w]) => n + w, 0);
		return top.map(([b, w]) => [b, w / all]);
	};

	const top = neck[1] - m(PACK.below);
	const bottom = top - m(PACK.height);
	const back = Math.min(...kept.filter((q) => Math.abs(q.at[0]) < m(PACK.width / 3) && q.at[1] < top && q.at[1] > bottom).map((q) => q.at[2]));
	const centre = [0, (top + bottom) / 2, back - m(PACK.off) - m(PACK.depth) / 2];
	const half = [m(PACK.width) / 2, m(PACK.height) / 2, m(PACK.depth) / 2];
	const r = m(PACK.round);

	/** A rounded box's corners, face by face, a grid each, with `keep` choosing which of its quads are made. */
	const box = (part, grow, keep) => {
		const faces = [
			[0, 1, 2, 1],
			[0, 1, 2, -1],
			[1, 2, 0, 1],
			[1, 2, 0, -1],
			[2, 0, 1, 1],
			[2, 0, 1, -1],
		];
		for (const [a, b, c, s] of faces) {
			const base = part.position.length / 3;
			for (let j = 0; j <= STEPS; j++)
				for (let i = 0; i <= STEPS; i++) {
					const unitAt = [0, 0, 0];
					unitAt[a] = ((i / STEPS) * 2 - 1) * s;
					unitAt[b] = (j / STEPS) * 2 - 1;
					unitAt[c] = s;
					const p = unitAt.map((v, k) => v * half[k]);
					const inner = p.map((v, k) => Math.max(-(half[k] - r), Math.min(half[k] - r, v)));
					const n = unit(sub(p, inner));
					const at = add(add(centre, inner), scale(n, r + grow));
					part.position.push(...at);
					part.normal.push(...n);
					part.lift.push(0, 0, -1);
					part.uv.push((at[a] / metre) * 2.5, (at[b] / metre) * 2.5);
					part.on.push(weigh(at));
				}
			for (let j = 0; j < STEPS; j++)
				for (let i = 0; i < STEPS; i++) {
					const [p, q, u, v] = [j * (STEPS + 1) + i, j * (STEPS + 1) + i + 1, (j + 1) * (STEPS + 1) + i, (j + 1) * (STEPS + 1) + i + 1].map((k) => base + k);
					const mid = [p, q, u, v].map((k) => part.position.slice(k * 3, k * 3 + 3)).reduce((x, y) => add(x, y)).map((x) => x / 4);
					if (keep && !keep(mid)) continue;
					part.index.push(p, q, v, p, v, u);
				}
		}
	};
	const part = (slot) => ({ slot, only: 'body', position: [], normal: [], lift: [], uv: [], on: [], index: [] });
	const canvas = part(0);
	const leather = part(1);
	box(canvas, 0);
	const flap = top - m(FLAP.down);
	box(leather, m(FLAP.thick), (p) => p[1] > flap && p[2] < centre[2] + half[2] * 0.6);

	// A strap's way, roughly, from the top of the pack over the shoulder and down the front, then round under the arm to the pack's foot.
	for (const side of [1, -1]) {
		const x = side * m(STRAP.from);
		const guide = [
			[x, top - m(0.02), back - m(0.02)],
			[x * 1.05, neck[1] + m(0.0), back + m(0.04)],
			[x * 1.15, neck[1] + m(0.02), neck[2]],
			[x * 1.25, neck[1] - m(0.04), neck[2] + m(0.1)],
			[x * 1.45, neck[1] - m(0.17), neck[2] + m(0.12)],
			[x * 1.9, neck[1] - m(0.3), neck[2] + m(0.04)],
			[x * 2.05, bottom + m(0.12), back - m(0.02)],
			[side * (half[0] - r), bottom + m(0.06), centre[2] + half[2] * 0.5],
		];
		const way = [];
		for (let s = 0; s <= ALONG; s++) {
			const t = (s / ALONG) * (guide.length - 1);
			const k = Math.min(guide.length - 2, Math.floor(t));
			const f = t - k;
			const [p0, p1, p2, p3] = [guide[Math.max(0, k - 1)], guide[k], guide[k + 1], guide[Math.min(guide.length - 1, k + 2)]];
			way.push(p1.map((_, i) => 0.5 * (2 * p1[i] + (-p0[i] + p2[i]) * f + (2 * p0[i] - 5 * p1[i] + 4 * p2[i] - p3[i]) * f * f + (-p0[i] + 3 * p1[i] - 3 * p2[i] + p3[i]) * f * f * f)));
		}
		// Laid on the skin: on the nearest of it, off it along the way it faces, but never into the pack.
		let laid = way.map((p) => {
			const near = nearest(p);
			const at = near.reduce((s, q) => add(s, q.at), [0, 0, 0]).map((v) => v / near.length);
			const out = unit(near.reduce((s, q) => add(s, q.normal ?? unit(sub(q.at, [0, q.at[1], 0]))), [0, 0, 0]));
			return { at: add(at, scale(out, m(STRAP.off))), out };
		});
		for (let pass = 0; pass < 3; pass++)
			laid = laid.map((l, i) => (i === 0 || i === laid.length - 1 ? l : { at: scale(add(add(laid[i - 1].at, laid[i + 1].at), scale(l.at, 2)), 0.25), out: unit(add(add(laid[i - 1].out, laid[i + 1].out), l.out)) }));
		laid[0] = { ...laid[0], at: way[0] };
		laid[laid.length - 1] = { ...laid[laid.length - 1], at: way[way.length - 1] };
		for (const face of [1, -1]) {
			const base = leather.position.length / 3;
			laid.forEach(({ at, out }, i) => {
				const along = unit(sub(laid[Math.min(laid.length - 1, i + 1)].at, laid[Math.max(0, i - 1)].at));
				const across = unit(cross(along, out));
				const n = scale(out, face);
				for (const w of [-1, 1]) {
					const p = add(add(at, scale(across, (w * m(STRAP.wide)) / 2)), scale(out, (face * m(FLAP.thick)) / 2));
					leather.position.push(...p);
					leather.normal.push(...n);
					leather.lift.push(...out);
					leather.uv.push(w * 0.25 + 0.5, (i / ALONG) * 4);
					leather.on.push(weigh(p));
				}
			});
			for (let i = 0; i < laid.length - 1; i++) {
				const [a, b, c, d] = [0, 1, 2, 3].map((k) => base + i * 2 + k);
				if (face > 0) leather.index.push(a, b, d, a, d, c);
				else leather.index.push(a, d, b, a, c, d);
			}
		}
	}
	return [canvas, leather].map((p) => ({ ...p, position: Float32Array.from(p.position), normal: Float32Array.from(p.normal), lift: Float32Array.from(p.lift), uv: Float32Array.from(p.uv), index: Uint32Array.from(p.index) }));
}
