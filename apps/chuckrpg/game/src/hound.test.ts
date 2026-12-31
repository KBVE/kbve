import { Mesh, ShaderMaterial, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import { Coat } from './blood';
import { Hound, RISES, hauled, rises, type Husk, type Moves } from './hound';
import { rig } from './rig.fixture';
import { heard, told } from './risen';
import { worried } from './spells/raised-wolf';
import { SEAMS, Wolf } from './wolf';

vi.mock('./rotten', () => ({ rotten: (of: unknown) => of }));

const model = await rig('wolf');
const TICK = 1 / 60;
const ground = { ground: () => 0 } as never;
const off = (limb: string) => SEAMS.without(0, SEAMS.cuts.findIndex((c) => c.limb === limb));

function husk(gone = 0): Husk {
	const figure = model.body();
	figure.add(Object.assign(new Mesh(undefined, new ShaderMaterial({ uniforms: { map: { value: null } } })), { name: 'body' }));
	return { figure, clips: model.clips, blood: new Coat(), gone, coat: 0, body: null as never };
}
const does = (d: Moves['does'], begun = 1, pace = 0): Moves => ({ x: 0, z: 0, yaw: 0, does: d, begun, pace });
const head = (of: Wolf) => of.figure.getObjectByName('Wolf_-Head')!.getWorldPosition(new Vector3()).y;

it('gets up without its tail, but not without its head or a leg', () => {
	expect([rises(0), rises(off('tail'))]).toEqual([true, true]);
	for (const limb of ['head', 'fore_l', 'hind_r']) expect(rises(off(limb)), limb).toBe(false);
});

it('is hauled from where it lies to its feet, and lies still at first', () => {
	expect([hauled(0), hauled(0.2), hauled(1)]).toEqual([0, 0, 1]);
	const hound = new Hound({ ground }, husk(off('tail')));
	hound.goes(TICK, does('idle'));
	const low = head(hound);
	expect(hound.up).toBe(false);
	for (let t = 0; t < RISES + 1; t += TICK) hound.goes(TICK, does('howl'));
	expect(hound.up).toBe(true);
	expect(head(hound)).toBeGreaterThan(low + 0.4);
	expect(hound.gone).toBe(off('tail'));
});

it('hangs its head as it stands, more than one that lives, and lifts it to bite', () => {
	const hound = new Hound({ ground }, husk(), false);
	const wolf = new Wolf(model.body(), model.clips, { x: 0, z: 0 }, 0, { ground: () => 0, clear: () => true });
	const led = { x: 0, z: 0, y: 0, yaw: 0, kind: 'timber-wolf' as const, left: 1, does: 'idle' as const, begun: 1, pace: 0 };
	let [dead, live] = [0, 0];
	for (let t = 0; t < 2; t += TICK) {
		hound.goes(TICK, does('idle'));
		wolf.follow(TICK, led);
		[dead, live] = [dead + head(hound), live + head(wolf)];
	}
	expect(dead).toBeLessThan(live - 0.1);
	const hung = head(hound);
	hound.goes(TICK, does('bite', 2));
	for (let t = 0; t < 0.4; t += TICK) hound.goes(TICK, does('bite', 2));
	expect(head(hound)).toBeGreaterThan(hung);
});

it('is no more than whole when mended, and stays down once it has fallen', () => {
	const hound = new Hound({ ground }, husk(), false);
	hound.health = 10;
	hound.mends(0.5);
	expect(hound.health).toBe(10 + hound.most / 2);
	hound.mends(1);
	expect(hound.health).toBe(hound.most);
	hound.goes(TICK, does('die', 2));
	hound.mends(1);
	expect([hound.fallen, hound.left]).toEqual([true, 0]);
});

it('is told of by its coat, in what the zone lets through', () => {
	expect(told('wolf', 2)).toMatch(/^[a-z0-9-]+$/);
	expect(heard(told('wolf', 2))).toEqual({ kind: 'wolf', face: 2 });
});

it('goes back for the limb it has hurt most, while it can reach it and there is something left of it', () => {
	const limb = (name: string, y: number, health: number, hurt: number) => ({ name, a: new Vector3(0, y, 0), b: new Vector3(0, y + 0.3, 0), r: 0.05, health, hurt });
	const [head, thigh, shin, foot] = [limb('head', 1.6, 1, 0.9), limb('thigh', 0.5, 2, 0.5), limb('shin', 0.2, 2, 0.2), limb('foot', 0.1, 0, 1)];
	expect(worried([head, thigh, shin, foot], 0.5)).toBe(thigh);
	expect(worried([limb('thigh', 0.5, 4, 0)], 0.5)).toBeUndefined();
});
