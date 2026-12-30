/// The client's hitch log (`game/src/hitch/record.rs`, behind `clock`) read into records and a summary.

export interface Leg {
	name: string;
	/// Every frame drawn in it, over budget or not.
	frames: number;
	/// What `window.rareiconHitches` held, as the client wrote it.
	lines: string[];
}

export interface Hitch {
	leg: string;
	/// Frames since the game began, and seconds, when this one ended.
	frame: number;
	at_s: number;
	/// Under the loading cover, where nobody sees it.
	covered: boolean;
	ms: number;
	busy: number;
	ticks: number;
	made: {
		spawned: number;
		despawned: number;
		images: number;
		meshes: number;
		pipelines: number;
	};
	/// Null on a build with no pool to ask; empty at no workers. `in_flight` is
	/// pushed and not finished at the frame's end, the others the frame's own.
	pool: {
		workers: number;
		pushed: number;
		popped: number;
		finished: number;
		in_flight: number;
	} | null;
	systems: { name: string; ms: number }[];
}

/// A frame delivered on the refresh reads a hair past it.
const SLOP = 0.5;
const WORST = 10;
const RANKED = 15;

/// Schedules and waits, which hold everything; `game/tools/soak.py` leaves out the same.
const HOLDERS = [
	'run_main',
	'run_render_schedule',
	'run_fixed_main',
	'FixedMain',
	'prepare_windows',
];

const numbers = (of: unknown, names: string[]) =>
	typeof of === 'object' &&
	of !== null &&
	names.every((name) => typeof (of as Record<string, unknown>)[name] === 'number');

const readable = (found: Hitch) =>
	numbers(found, ['frame', 'at_s', 'ms', 'busy', 'ticks']) &&
	typeof found.covered === 'boolean' &&
	numbers(found.made, ['spawned', 'despawned', 'images', 'meshes', 'pipelines']) &&
	(found.pool === null ||
		numbers(found.pool, ['workers', 'pushed', 'popped', 'finished', 'in_flight'])) &&
	Array.isArray(found.systems) &&
	found.systems.every((system) => typeof system?.name === 'string' && numbers(system, ['ms']));

export const parse = (leg: string, line: string): Hitch => {
	let found: Hitch | undefined;
	try {
		found = JSON.parse(line);
	} catch {
		// Said below, with the line.
	}
	if (!found || !readable(found)) {
		throw new Error(`not a hitch record this reads; did record.rs change? ${line}`);
	}
	return { ...found, leg };
};

/**
 * Every leg's records.
 *
 * Throws rather than hand back a run that measured nothing: a module built
 * without `clock` and a game that stopped both look like one with no hitches.
 */
export const collect = (legs: Leg[]): Hitch[] => {
	const still = legs.filter((leg) => leg.frames === 0);
	if (legs.length === 0 || still.length > 0) {
		throw new Error(
			`nothing measured: no frame was drawn in ${still.map((leg) => leg.name).join(', ') || 'a run with no legs'}`,
		);
	}
	const hitches = legs.flatMap((leg) => leg.lines.map((line) => parse(leg.name, line)));
	if (hitches.length === 0) {
		throw new Error(
			'nothing measured: the game wrote no hitch records, not even for its startup; is the module built with FEATURES=clock?',
		);
	}
	return hitches;
};

export const jsonl = (hitches: Hitch[]) =>
	hitches.map((hitch) => `${JSON.stringify(hitch)}\n`).join('');

const worst = (hitches: Hitch[]) => hitches.reduce((most, hitch) => Math.max(most, hitch.ms), 0);

const past = (hitches: Hitch[], hz: number) =>
	hitches.filter((hitch) => hitch.ms > 1_000 / hz + SLOP).length;

const blamed = (hitch: Hitch) =>
	hitch.systems.filter(({ name }) => !HOLDERS.some((holder) => name.includes(holder)));

const ranked = (hitches: Hitch[]) => {
	const systems = new Map<string, { frames: number; most: number; total: number }>();
	for (const { name, ms } of hitches.flatMap(blamed)) {
		const seen = systems.get(name) ?? { frames: 0, most: 0, total: 0 };
		systems.set(name, {
			frames: seen.frames + 1,
			most: Math.max(seen.most, ms),
			total: seen.total + ms,
		});
	}
	return [...systems]
		.sort(([, a], [, b]) => b.frames - a.frames || b.total - a.total)
		.slice(0, RANKED)
		.map(
			([name, { frames, most, total }]) =>
				`  x${String(frames).padEnd(5)} max ${most.toFixed(1).padStart(6)} total ${total.toFixed(1).padStart(8)}  ${name}`,
		);
};

const counted = (name: string, hitches: Hitch[], none: string) =>
	hitches.length === 0
		? `${name}: ${none}`
		: `${name}: ${hitches.length} recorded, worst ${worst(hitches).toFixed(1)}ms, ${past(hitches, 120)} over 8.3ms, ${past(hitches, 60)} over 16.7ms`;

/** Throws as `collect` does. */
export const summarize = (title: string, legs: Leg[]): string => {
	const hitches = collect(legs);
	const covered = hitches.filter((hitch) => hitch.covered);
	const played = hitches.filter((hitch) => !hitch.covered);
	const drawn = legs.reduce((sum, leg) => sum + leg.frames, 0);
	const lines = [
		title,
		counted('under the cover', covered, 'no frame over budget recorded'),
		counted('in play', played, `no frame over budget recorded, of ${drawn} drawn in all`),
		'',
		'by leg:',
		...legs.map((leg) => {
			const own = hitches.filter((hitch) => hitch.leg === leg.name);
			return `  ${leg.name.padEnd(10)} ${leg.frames} frames, ${own.length} recorded, worst ${worst(own).toFixed(1)}ms`;
		}),
		'',
		`worst ${WORST}:`,
		...[...hitches]
			.sort((a, b) => b.ms - a.ms)
			.slice(0, WORST)
			.map((hitch) => {
				const dearest = blamed(hitch)
					.slice(0, 3)
					.map(({ name, ms }) => `${name} ${ms.toFixed(1)}`);
				return `  ${hitch.ms.toFixed(1).padStart(7)}ms busy ${hitch.busy.toFixed(1)} ${hitch.leg}${hitch.covered ? ' covered' : ''}  ${dearest.join('; ')}`;
			}),
	];
	for (const [where, some] of [
		['in play', played],
		['under the cover', covered],
	] as const) {
		if (some.length > 0) lines.push('', `most blamed ${where}:`, ...ranked(some));
	}
	return `${lines.join('\n')}\n`;
};
