// Raises the mountains and has rivers wear them down, as src/ranges.json, which src/ranges.ts reads.
// Rock rises toward ridges and `PEAKS` while each stream cuts by how much land drains through it (stream power), and slopes too steep for their rock fall.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const vite = await createServer({ root, server: { middlewareMode: true, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } });
const [{ PEAKS, smooth }, { lies }, { AWAY, SPACED, written }] = await Promise.all(['relief', 'valley', 'ranges'].map((name) => vite.ssrLoadModule(`/src/${name}.ts`)));
await vite.close();

const SIDE = (AWAY * 2) / SPACED + 1;
const ALL = SIDE * SIDE;
const STEPS = 260;
/** How fast streams cut, how fast rock comes up again, and how much slopes creep, all by step. */
const [CUTS, RISES, CREEPS] = [0.02, 0.008, 0.035];
/** The steepest a slope stands. Beds of harder and softer rock, `BED` metres thick, stand steeper and less so. */
const [STANDS, BED] = [0.98, 46];

const hash = (i, j, salt) => {
	let t = Math.imul(i * 374761393 + j * 668265263 + salt * 1442695041, 1274126177);
	t = Math.imul(t ^ (t >>> 13), 1103515245);
	return ((t ^ (t >>> 16)) >>> 0) / 2 ** 32;
};
/** Noise without the squares that `roll` shows on a mountain's scale, -1 to 1. */
function swell(x, z, size, salt) {
	const [u, v] = [x / size, z / size];
	const [i, j] = [Math.floor(u), Math.floor(v)];
	const [a, b] = [u - i, v - j];
	const ease = (t) => t * t * t * (t * (t * 6 - 15) + 10);
	const at = (p, q) => {
		const way = hash(i + p, j + q, salt) * Math.PI * 2;
		return Math.cos(way) * (a - p) + Math.sin(way) * (b - q);
	};
	const row = (q) => at(0, q) + (at(1, q) - at(0, q)) * ease(a);
	return (row(0) + (row(1) - row(0)) * ease(b)) * 1.5;
}
let seed = 9;
const random = () => {
	seed = (seed + 0x6d2b79f5) | 0;
	let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
	t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
	return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
};

/** How high the land would stand if nothing wore it, how hard it is, and where its beds of rock are bent up or down. */
const [high, wants, hard, bent] = Array.from({ length: 4 }, () => new Float32Array(ALL));
/** What is left as it is: the valley's floor, and the rim, where all water goes. */
const still = new Uint8Array(ALL);
for (let k = 0; k < ALL; k++) {
	const [i, j] = [k % SIDE, Math.floor(k / SIDE)];
	const [x, z] = [i * SPACED - AWAY, j * SPACED - AWAY];
	const { low, rises, wild } = lies(x, z);
	const [u, v] = [x + swell(x, z, 520, 1) * 150 + swell(x, z, 190, 2) * 50, z + swell(x, z, 520, 3) * 150 + swell(x, z, 190, 4) * 50];
	const ridge = 1 - Math.abs(swell(u, v, 620, 5));
	let up = (70 + ridge ** 2.2 * 170 * (0.75 + 0.5 * swell(u, v, 300, 6))) * (1 + 0.3 * smooth(700, 1500, Math.hypot(x, z)));
	for (const p of PEAKS) {
		const [dx, dz] = [x + (u - x) * 0.35 - p.x, z + (v - z) * 0.35 - p.z];
		const way = Math.atan2(dz, dx);
		// Its arms go further out one way than another.
		const arm = 1.06 + 0.1 * Math.cos(way * 3 + p.x) + 0.06 * Math.cos(way * 2 + p.z);
		const to = 1 - Math.hypot(dx, dz) / (p.wide * 1.15 * arm);
		if (to <= 0) continue;
		const own = p.high * 1.12 * to ** 1.35;
		up = Math.max(up, own) + Math.min(up, own) * 0.12 * to;
	}
	wants[k] = low * (1 + 0.25 * wild) + rises * up * 1.35 * (1 + 0.1 * swell(x, z, 120, 7));
	hard[k] = 1 + 0.5 * swell(x, z, 240, 8) + 0.3 * swell(x, z, 70, 9);
	bent[k] = swell(x, z, 340, 10) * 60 + swell(x, z, 90, 11) * 12;
	const rim = i === 0 || j === 0 || i === SIDE - 1 || j === SIDE - 1;
	still[k] = +(wild === 0 || rim);
	high[k] = wild === 0 ? low : rim ? wants[k] * 0.45 : low + (wants[k] - low) * 0.3 + random() * 3;
}

const AROUND = [-1, 0, 1, -1, 1, -1, 0, 1].map((di, q) => [di, [-1, -1, -1, 0, 0, 1, 1, 1][q]]).map(([di, dj]) => ({ to: dj * SIDE + di, far: Math.hypot(di, dj) * SPACED }));
const [into, order, first, kids] = [new Int32Array(ALL), new Int32Array(ALL), new Int32Array(ALL + 1), new Int32Array(ALL)];
const [far, drains] = [new Float32Array(ALL), new Float32Array(ALL)];
const creep = (much) => {
	const was = high.slice();
	for (let k = SIDE; k < ALL - SIDE; k++) if (!still[k]) high[k] += ((was[k - 1] + was[k + 1] + was[k - SIDE] + was[k + SIDE]) / 4 - was[k]) * much;
};
for (let step = 0; step < STEPS; step++) {
	first.fill(0);
	for (let k = 0; k < ALL; k++) {
		into[k] = k;
		if (still[k]) continue;
		let most = 0;
		for (const { to, far: d } of AROUND) {
			// By chance among the ways down, or valleys would run along the grid.
			const falls = ((high[k] - high[k + to]) / d) * (0.55 + 0.9 * random());
			if (falls > most) [most, into[k], far[k]] = [falls, k + to, d];
		}
		if (into[k] !== k) first[into[k] + 1]++;
	}
	for (let k = 0; k < ALL; k++) first[k + 1] += first[k];
	const next = first.slice();
	for (let k = 0; k < ALL; k++) if (into[k] !== k) kids[next[into[k]]++] = k;
	// Each after what it drains into.
	let n = 0;
	for (let k = 0; k < ALL; k++) {
		if (into[k] !== k) continue;
		let top = n;
		order[n++] = k;
		while (top < n) {
			const at = order[top++];
			for (let e = first[at]; e < first[at + 1]; e++) order[n++] = kids[e];
		}
	}
	drains.fill(SPACED * SPACED);
	for (let a = n - 1; a >= 0; a--) if (into[order[a]] !== order[a]) drains[into[order[a]]] += drains[order[a]];
	for (let a = 0; a < n; a++) {
		const k = order[a];
		if (still[k]) continue;
		const risen = high[k] + RISES * (wants[k] - high[k]);
		if (into[k] === k) {
			high[k] = risen;
			continue;
		}
		const under = high[into[k]];
		const cut = (CUTS * Math.sqrt(drains[k])) / far[k] / hard[k];
		const bed = Math.sin(((under + bent[k]) / BED) * Math.PI * 2);
		const steepest = under + STANDS * (0.75 + 0.35 * hard[k]) * (1 + 0.42 * bed) * far[k];
		const worn = Math.max(under + 0.01, (risen + cut * under) / (1 + cut));
		high[k] = worn > steepest ? steepest + (worn - steepest) * 0.4 : worn;
	}
	creep(CREEPS);
}
creep(0.25);

/** Where each peak's own top came to be, which rivers move. */
const tops = Object.fromEntries(
	PEAKS.map((p) => {
		let top = [p.x, p.z, -Infinity];
		const near = Math.round(130 / SPACED);
		for (let dj = -near; dj <= near; dj++)
			for (let di = -near; di <= near; di++) {
				const [i, j] = [Math.round((p.x + AWAY) / SPACED) + di, Math.round((p.z + AWAY) / SPACED) + dj];
				const h = high[j * SIDE + i];
				if (Math.hypot(di, dj) <= near && h > top[2]) top = [i * SPACED - AWAY, j * SPACED - AWAY, h];
			}
		console.log(`${p.id}: ${Math.round(top[2])} m, ${Math.round(Math.hypot(top[0] - p.x, top[1] - p.z))} m aside`);
		return [p.id, top.slice(0, 2)];
	}),
);
const out = JSON.stringify({ tops, heights: written(high) });
writeFileSync(`${root}src/ranges.json`, out + '\n');
console.log(`ranges.json ${out.length} bytes`);
