import { describe, expect, test } from 'vitest';
import { collect, jsonl, parse, summarize, type Leg } from './hitches';

/// As `a_record_is_these_fields_and_no_others` in record.rs has it, and a schedule.
const COVERED =
	'{"frame":41,"at_s":2.5,"covered":true,"ms":220.5,"busy":180.2,"ticks":1,"made":{"spawned":900,"despawned":3,"images":12,"meshes":40,"pipelines":2},"pool":{"workers":7,"pushed":41,"popped":32,"finished":20,"in_flight":31},"systems":[{"name":"bevy_app::main_schedule::Main::run_main","ms":180.0},{"name":"rareicon::world::water::survey","ms":90.5}]}';
const PLAYED =
	'{"frame":90,"at_s":4.0,"covered":false,"ms":33.4,"busy":21.0,"ticks":2,"made":{"spawned":0,"despawned":0,"images":0,"meshes":0,"pipelines":0},"pool":null,"systems":[{"name":"rareicon::iso::ground<[u8; 4], Foo>::{{closure}}","ms":12.25},{"name":"rareicon::world::water::survey","ms":3.0}]}';
const MINOR =
	'{"frame":91,"at_s":4.02,"covered":false,"ms":16.7,"busy":4.0,"ticks":1,"made":{"spawned":1,"despawned":0,"images":0,"meshes":0,"pipelines":0},"pool":{"workers":7,"pushed":0,"popped":0,"finished":0,"in_flight":0},"systems":[{"name":"rareicon::world::water::survey","ms":2.0}]}';

const leg = (name: string, lines: string[], frames = 100): Leg => ({ name, frames, lines });

describe('a record', () => {
	test('is read whole', () => {
		expect(parse('load', COVERED)).toEqual({
			leg: 'load',
			frame: 41,
			at_s: 2.5,
			covered: true,
			ms: 220.5,
			busy: 180.2,
			ticks: 1,
			made: { spawned: 900, despawned: 3, images: 12, meshes: 40, pipelines: 2 },
			pool: { workers: 7, pushed: 41, popped: 32, finished: 20, in_flight: 31 },
			systems: [
				{ name: 'bevy_app::main_schedule::Main::run_main', ms: 180 },
				{ name: 'rareicon::world::water::survey', ms: 90.5 },
			],
		});
	});

	test('may have no pool', () => {
		const hitch = parse('seams', PLAYED);
		expect(hitch.covered).toBe(false);
		expect(hitch.pool).toBeNull();
		expect(hitch.systems[0]).toEqual({
			name: 'rareicon::iso::ground<[u8; 4], Foo>::{{closure}}',
			ms: 12.25,
		});
	});

	test('in a shape this does not read is an error, not skipped', () => {
		expect(() => collect([leg('load', [COVERED, 'over: a new shape'])])).toThrow(/a new shape/);
		const { made: _, ...without } = JSON.parse(COVERED);
		expect(() => parse('load', JSON.stringify(without))).toThrow(/not a hitch record/);
	});
});

describe('a run that measured nothing is never a clean one', () => {
	test('no records', () => {
		const legs = [leg('load', []), leg('town', [])];
		expect(() => summarize('t', legs)).toThrow(/wrote no hitch records.*FEATURES=clock/);
	});

	test('no legs', () => {
		expect(() => summarize('t', [])).toThrow(/nothing measured/);
	});

	test('a game that stopped part way', () => {
		const legs = [leg('load', [COVERED]), leg('menus', [], 0)];
		expect(() => summarize('t', legs)).toThrow(/no frame was drawn in menus/);
	});
});

describe('a summary', () => {
	const legs = [leg('load', [COVERED]), leg('town', [PLAYED, MINOR], 500)];
	const said = summarize('webgpu 1.2.3', legs);

	test('tells startup from play', () => {
		expect(said).toContain(
			'under the cover: 1 recorded, worst 220.5ms, 1 over 8.3ms, 1 over 16.7ms',
		);
		expect(said).toContain('in play: 2 recorded, worst 33.4ms, 2 over 8.3ms, 1 over 16.7ms');
		expect(said).toContain('town       500 frames, 2 recorded, worst 33.4ms');
	});

	test('ranks systems by the frames they were in, and leaves the schedules out', () => {
		const play = said.slice(
			said.indexOf('most blamed in play'),
			said.indexOf('most blamed under'),
		);
		expect(play).toMatch(/x2 +max +3\.0 total +5\.0 {2}rareicon::world::water::survey/);
		expect(play.indexOf('water::survey')).toBeLessThan(play.indexOf('iso::ground'));
		expect(said).not.toContain('run_main');
	});

	test('says so when only startup was over budget', () => {
		expect(summarize('t', [leg('load', [COVERED]), leg('town', [], 900)])).toContain(
			'in play: no frame over budget recorded, of 1000 drawn in all',
		);
	});
});

test('jsonl is a record a line', () => {
	const rows = jsonl(collect([leg('load', [COVERED, PLAYED])]))
		.trimEnd()
		.split('\n');
	expect(rows.map((row) => JSON.parse(row).ms)).toEqual([220.5, 33.4]);
});
