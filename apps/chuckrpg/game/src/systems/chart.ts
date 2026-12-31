import type { DataTexture } from 'three';
import { hourly } from '../clock';
import { CELL, SPAN, type Spot } from '../dungeon';
import { Bulk, Enemy, Hide, Mark, Side, bodies, bulks, type Game, type System } from '../game';
import { Chart, leaf, type Box, type Lens, type Mark as Put } from '../map';
import { arrange, type Shows } from '../marking';
import { PLACES, finds, known, legible } from '../places';
import { FIRST, SHEET, WIDE, resheeted, survey } from '../sheet';
import type { Asked, Drawn } from '../sheet.worker';
import type { Sign } from '../signs';
import { floorOf } from '../stairs';
import type { View } from '../ui';
import { HAMLET, HOUSE, PIER, TOLL } from '../valley';
import { HELD } from '../walked';
import { words, type Word } from '../words';

/** How many pixels a metre is as the map is opened, in the valley and below. */
const OPENS = { valley: 1.7, dungeon: 3.4 };
/** How often what is about the player is taken in while they stand still, in seconds. */
const LOOKS = 0.4;
/** How near its pin the middle of the map is as that is taken out again, in pixels. */
const PULLS = 12;

/** The tollhouse as one block over the road, and the houses. */
const BOXES: readonly Box[] = [
	(({ from, to }) => ({ x: TOLL.x + Math.cos(TOLL.yaw) * ((from + to) / 2), z: TOLL.z - Math.sin(TOLL.yaw) * ((from + to) / 2), yaw: TOLL.yaw, w: to - from, d: HOUSE.d }))({ from: PIER.from, to: HOUSE.to }),
	...HAMLET.map(({ block }) => block),
];

const BELOW: Partial<Record<Sign, Word>> = { up: 'chart.up', down: 'chart.down', out: 'chart.out', lift: 'chart.lift', altar: 'chart.altar', hall: 'chart.hall' };

const where = ({ outside }: Pick<Game, 'outside'>) => (outside ? 'valley' : 'dungeon');

/** What the map shows where the player is, those that matter most first. */
function shown(game: Game, { zoom }: Lens): Shows[] {
	const pin = game.pins[where(game)];
	const called = ({ name, ...rest }: Spot & { sign: Sign; name?: Word }): Shows => ({ ...rest, ...(name && { name: words(name) }) });
	const horses = bulks(game).filter((e) => Mark[e]?.kind === 'mount' && !Hide[e]?.dead()).map((e): Shows => ({ sign: 'horse', herds: true, x: Bulk[e].at.x, z: Bulk[e].at.z }));
	const allies = bodies(game).filter((e) => Side[e] === 'ally' && !Enemy[e].fallen).map((e): Shows => ({ sign: 'ally', herds: true, x: Enemy[e].at.x, z: Enemy[e].at.z }));
	const others = game.others.map(({ x, z, name }): Shows => ({ sign: 'fellow', x, z, name }));
	const still = game.outside
		? PLACES.filter((p) => known(p, game.found) && legible(p, zoom)).map(({ sign, name, x, z }) => called({ sign, name, x, z }))
		: [...game.walked.signs].filter(([id]) => !game.lairs.get(id.slice('hall '.length))?.dead).map(([, s]) => called({ ...s, name: BELOW[s.sign] }));
	return [...(pin ? [{ sign: 'pin' as const, stays: true, ...pin }] : []), ...others, ...still, ...horses, ...allies];
}

export function open(game: Game): void {
	game.map = { x: game.feet.x, z: game.feet.z, zoom: game.outside ? OPENS.valley : OPENS.dungeon, north: game.north };
}

/** Puts the player's pin where the middle of the map is, or takes it out if it is there. */
export function pin({ map, pins, outside }: Pick<Game, 'map' | 'pins' | 'outside'>): void {
	if (!map) return;
	const on = where({ outside });
	const had = pins[on];
	if (had && Math.hypot(had.x - map.x, had.z - map.z) * map.zoom < PULLS) delete pins[on];
	else pins[on] = { x: map.x, z: map.z };
}

/** What is written over the map, and where its signs go. */
export function named(game: Game, lens: Lens, width: number, height: number): NonNullable<View['map']> & { marks: Put[] } {
	const kept = [{ x: width / 2, y: 29, w: 230, h: 40 }, { x: 260, y: height - 24, w: 520, h: 18 }];
	return { title: words(game.outside ? 'floors.valley' : floorOf(Math.floor(game.feet.x / SPAN)).name), ...arrange(shown(game, lens), lens, width, height, kept, game.feet) };
}

/** Keeps what the map is drawn from, and draws it instead of the room while it is open. */
export function charts(game: Game): { run: System; draw: () => boolean } {
	const { feet, found, stage, walked, warren } = game;
	const chart = new Chart(stage.renderer);
	const cells = leaf(new Float32Array(HELD * HELD * 4), HELD);
	/** The sheet of what is near and the one under it: what was asked for last, and what is drawn from. */
	const sheets = [SHEET, WIDE].map((of) => ({ of, asked: null as Spot | null, ground: null as { sheet: DataTexture; from: Spot; cell: number } | null }));
	let works: Worker | null = null;
	function take({ at, data, wide }: Drawn): void {
		const to = sheets[+wide];
		const half = (to.of.n / 2) * to.of.cell;
		to.ground?.sheet.dispose();
		to.ground = { sheet: leaf(data, to.of.n), from: { x: at.x - half, z: at.z - half }, cell: to.of.cell };
	}
	function ask(asks: Asked): void {
		if (!works) {
			works = new Worker(new URL('../sheet.worker.ts', import.meta.url), { type: 'module' });
			works.onmessage = ({ data }: MessageEvent<Drawn>) => take(data);
			// Where no worker may run it is done here, late but whole.
			works.onerror = () => sheets.forEach(({ of, asked }, i) => asked && take({ ...survey(asked, of), wide: i > 0 }));
		}
		works.postMessage(asks);
	}

	let [cell, since] = ['', 0];
	function look(dt: number): void {
		const here = `${Math.floor(feet.x / CELL)},${Math.floor(feet.z / CELL)}`;
		if (here === cell && (since += dt) < LOOKS) return;
		[cell, since] = [here, 0];
		walked.see(warren, feet);
	}

	let drawn: Lens | null = null;
	let corner: Spot = { x: 0, z: 0 };
	return {
		run: (dt) => {
			if (!game.outside) return look(dt);
			for (const [i, s] of sheets.entries()) {
				const at = resheeted(s.asked ?? FIRST, feet, s.of) ?? (s.asked ? null : FIRST);
				if (at) ask({ at: (s.asked = at), wide: i > 0 });
			}
			game.trod.see(feet);
			for (const p of finds(feet, found)) {
				found.add(p.id);
				if (p.name && !p.plain) game.pack.news.push(words('news.marked', { place: words(p.name) }));
			}
		},
		draw: () => {
			const { map: lens, outside } = game;
			if (!lens) return !!(drawn = null);
			if (!outside && drawn !== lens) {
				const from = walked.sheet(feet, cells.image.data as Float32Array);
				corner = { x: from.x * CELL, z: from.z * CELL };
				cells.needsUpdate = true;
			}
			drawn = lens;
			const { night, sunAt } = hourly(game.hours);
			const { width, height } = stage.canvas;
			chart.draw({
				lens,
				...(outside ? (sheets[0].ground ?? { sheet: null, from: FIRST, cell: SHEET.cell }) : { sheet: cells, from: corner, cell: CELL }),
				wide: outside ? sheets[1].ground : null,
				below: !outside,
				boxes: outside ? BOXES : [],
				marks: named(game, lens, width, height).marks,
				trod: game.trod,
				night: outside ? night : 0,
				low: outside ? Math.max(0, 1 - Math.abs(sunAt.y - 0.08) / 0.26) : 0,
				you: { x: feet.x, z: feet.z, yaw: game.me.yaw },
			});
			return true;
		},
	};
}
