import { Frustum, Matrix4, PerspectiveCamera, ShaderMaterial, Vector3, type InstancedMesh } from 'three';
import { describe, expect, it } from 'vitest';
import { Boulders, block, broken } from './boulders';
import { GIRTH } from './foe';
import { clear, clearance, path } from './horse';
import { HAMLET, TOP, boulders, footing, ground, height, road, shore, standing, stony, woods } from './valley';
import { Ways } from './ways';

const every = boulders({ x: 0, z: 0 });
const all = every.filter((b) => b.tall === 1);
const crags = every.filter((b) => b.tall > 1);

describe('the boulders', () => {
	it('lie on the mountains, off the road, the houses and the water', () => {
		expect(all.length).toBeGreaterThan(600);
		expect(all.length).toBeLessThan(2500);
		for (const b of all) {
			expect(Math.abs(b.x - road(b.z))).toBeGreaterThan(13);
			expect(shore(b.x, b.z)).toBeGreaterThan(5);
			for (const h of HAMLET) expect(Math.hypot(h.x - b.x, h.z - b.z)).toBeGreaterThan(20);
			expect(b.y).toBeLessThanOrEqual(ground(b) + 1e-6);
			expect(b.y).toBeGreaterThan(height(b.x, b.z) - b.r - 1);
		}
	});

	it('are the same wherever they are looked at from', () => {
		const from = (x: number, z: number) => boulders({ x, z }).filter((b) => Math.abs(b.x - 200) < 150 && Math.abs(b.z) < 150);
		expect(from(256, 64)).toEqual(from(0, 0));
		expect(from(0, 0).length).toBeGreaterThan(10);
	});

	it('stop whoever walks into one, and an arrow, which goes over it', () => {
		for (const b of all.filter((b) => b.r > 1.5).slice(0, 20)) {
			const at = { x: b.x + 0.05, z: b.z };
			footing.collide(at, 0.3, b.y);
			expect(Math.hypot(at.x - b.x, at.z - b.z)).toBeGreaterThan(b.r);
			expect(standing(b).some(({ a, r }) => r === b.r && a.x === b.x)).toBe(true);
			const up = ground(b) + b.r * (TOP + 0.4);
			const over = footing.struck(new Vector3(b.x, up, b.z - 0.2), new Vector3(b.x, up, b.z + 0.2));
			expect(over).toBeNull();
		}
	});

	const layer = (g: Boulders, n: number) => g.children.filter((c) => c.layers.isEnabled(n)) as InstancedMesh[];
	const copies = (all: InstancedMesh[]) => all.filter((m) => m.visible).flatMap((m) => Array.from({ length: m.count }, (_, i) => Array.from(m.instanceMatrix.array.slice(i * 16, i * 16 + 16)).join()));

	it('are one draw for each shape, wherever one stands and looks, and none is left out that is in view and large enough', () => {
		const group = new Boulders(new ShaderMaterial());
		group.lie(every);
		expect(group.children.length).toBe(30);
		const eye = new PerspectiveCamera(70, 16 / 9, 0.05, 900);
		const view = new Frustum();
		let [least, most] = [Infinity, 0];
		for (const [x, z] of [[0, 0], [200, -150], [-120, 90]])
			for (let turn = 0; turn < 8; turn++) {
				eye.position.set(x, height(x, z) + 1.6, z);
				eye.rotation.y = (turn * Math.PI) / 4;
				group.look(eye.position, eye);
				const drawn = new Set(copies(layer(group, 0)));
				view.setFromProjectionMatrix(new Matrix4().multiplyMatrices(eye.projectionMatrix, eye.matrixWorldInverse));
				group.look(eye.position);
				const whole = copies(layer(group, 0));
				expect(new Set(whole).size).toBe(whole.length);
				const wanted = whole.filter((m) => {
					const at = m.split(',').map(Number);
					return view.containsPoint(new Vector3(at[12], at[13], at[14]));
				});
				for (const m of wanted) expect(drawn.has(m)).toBe(true);
				[least, most] = [Math.min(least, drawn.size), Math.max(most, whole.length)];
				const near = every.filter((b) => Math.hypot(b.x - x, b.z - z) < (b.r * 160) / 2).length;
				expect(whole.length).toBeGreaterThanOrEqual(near);
			}
		expect(least).toBeLessThan(most / 2);
	});

	it('throw shadows from behind the player too, and tell the graphics card of nothing new while nobody moves', () => {
		const group = new Boulders(new ShaderMaterial());
		group.lie(every);
		const { x, z } = all[0];
		const eye = new PerspectiveCamera(70, 1, 0.05, 900);
		eye.position.set(x, all[0].y + 1.6, z);
		group.look(eye.position, eye);
		const near = every.filter((b) => Math.hypot(b.x - x, b.z - z) < 26);
		const thrown = new Set(copies(layer(group, 1)).map((m) => m.split(',').slice(12).join()));
		expect(near.length).toBeGreaterThan(0);
		expect(thrown.size).toBeGreaterThanOrEqual(near.length);
		const versions = () => (group.children as InstancedMesh[]).map((m) => m.instanceMatrix.version);
		const was = versions();
		group.look(eye.position, eye);
		expect(versions()).toEqual(was);
	});

	it('and crags let whoever follows or hunts the player get past them', () => {
		// As an ally or a foe goes: by the ways, which are known about the player, and held back by what stands there.
		const gets = (from: { x: number; z: number }, to: { x: number; z: number }) => {
			const ways = new Ways({ open: () => true, props: () => [], swung: () => 0 });
			const [at, who] = [{ ...from }, {}];
			for (let t = 0; t < 30 * 25; t++) {
				if (Math.hypot(to.x - at.x, to.z - at.z) < 1) return true;
				ways.update(1 / 30, to, () => standing(to, ground(to)));
				const way = ways.way(who, 1 / 30, at, to);
				if (!way) return false;
				[at.x, at.z] = [at.x + (way.x * 3) / 30, at.z + (way.z * 3) / 30];
				footing.collide(at, GIRTH, ground(at));
			}
			return false;
		};
		const stuck: string[] = [];
		let tried = 0;
		for (const b of [...crags.filter((_, i) => i % 16 === 0), ...all.filter((b) => b.r > 1.4).filter((_, i) => i % 8 === 0)])
			for (const turn of [0, 1.57]) {
				// As far off as ways are known.
				const off = Math.min(b.r + 3, 6);
				const [dx, dz] = [Math.cos(b.yaw + turn) * off, Math.sin(b.yaw + turn) * off];
				const [from, to] = [{ x: b.x + dx, z: b.z + dz }, { x: b.x - dx, z: b.z - dz }];
				for (const at of [from, to]) for (let i = 0; i < 8; i++) footing.collide(at, GIRTH, ground(at));
				if (Math.hypot(from.x - to.x, from.z - to.z) > 12.5) continue;
				tried++;
				if (!gets(from, to)) stuck.push([from.x, from.z, to.x, to.z].map((v) => v.toFixed(1)).join());
			}
		expect(tried).toBeGreaterThan(100);
		// About one in a hundred, where the way round goes on past where ways are known.
		expect(stuck.length, stuck.join(' ')).toBeLessThanOrEqual(0.015 * tried);
	});

	it('and crags are gone round by horses and wolves, not through', () => {
		for (const b of [...crags.filter((_, i) => i % 60 === 0), ...all.filter((b) => b.r > 1.4).filter((_, i) => i % 40 === 0)]) {
			expect(clearance(b)).toBeLessThanOrEqual(-b.r + 1e-6);
			const free = Array.from({ length: 16 }, (_, k) => ({ x: b.x + Math.cos(k * 0.3927) * 12, z: b.z + Math.sin(k * 0.3927) * 12 })).filter((p) => clearance(p) > 1);
			const from = free.find((p) => free.some((q) => Math.hypot(p.x - q.x, p.z - q.z) > 23.9));
			const to = from && free.find((p) => Math.hypot(p.x - from.x, p.z - from.z) > 23.9);
			if (!to) continue;
			expect(clear(from, to)).toBe(false);
			for (const p of path(from, to) ?? []) expect(stony(p.x, p.z)).toBeGreaterThan(0.3);
		}
	});

	it('are whole, and about as wide as what they stop', () => {
		for (let n = 0; n < 5; n++) {
			const at = broken(n).getAttribute('position');
			for (let i = 0; i < at.count; i++) {
				const out = Math.hypot(at.getX(i), at.getY(i), at.getZ(i));
				expect(out).toBeGreaterThan(0.6);
				expect(out).toBeLessThanOrEqual(1.05);
			}
			const rock = block(n).getAttribute('position');
			for (let i = 0; i < rock.count; i++) expect(Math.hypot(rock.getX(i), rock.getZ(i))).toBeLessThanOrEqual(1.07);
		}
	});

	it('are joined by crags, off the road and the houses, that no tree grows out of', () => {
		expect(crags.length).toBeGreaterThan(400);
		expect(crags.length).toBeLessThan(2000);
		const near = woods().filter((t) => Math.max(Math.abs(t.x), Math.abs(t.z)) < 300);
		for (const b of crags) {
			expect(Math.abs(b.x - road(b.z))).toBeGreaterThan(8);
			expect(shore(b.x, b.z)).toBeGreaterThan(5);
			for (const h of HAMLET) expect(Math.hypot(h.x - b.x, h.z - b.z)).toBeGreaterThan(30);
			expect(near.some((t) => Math.hypot(t.x - b.x, t.z - b.z) < b.r)).toBe(false);
			const at = { x: b.x + 0.05, z: b.z };
			for (let i = 0; i < 12; i++) footing.collide(at, 0.3, b.y);
			expect(Math.hypot(at.x - b.x, at.z - b.z)).toBeGreaterThan(b.r * 0.95);
		}
	});

	it('are those there are now when the ground is laid anew', () => {
		const [drawn, fresh] = [new Boulders(new ShaderMaterial()), new Boulders(new ShaderMaterial())];
		const at = new Vector3(0, 10, 0);
		const seen = (g: Boulders) => (g.look(at), copies(layer(g, 0)).sort());
		for (const some of [every.slice(0, 300), every, every.map((b, i) => (i ? b : { ...b, y: b.y + 1 })), every.slice(500)]) {
			drawn.lie(some);
			fresh.lie([]);
			expect(seen(fresh)).toEqual([]);
			fresh.lie(some);
			expect(seen(drawn)).toEqual(seen(fresh));
			expect(seen(drawn).length).toBeGreaterThan(0);
		}
		drawn.lie([]);
		expect(seen(drawn)).toEqual([]);
	});
});
