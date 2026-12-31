import { Mesh, Vector3 } from 'three';
import type { Caster, Look, Page, Shine } from '../book';
import { course } from '../ails';
import { fire, flame } from '../fire';
import { In, Struck, here, targets, type Game } from '../game';
import { spelldb } from '../rows';
import { trunk } from '../smite';
import { BLOW, FIRE, Motes } from '../sorcery';
import { meets } from '../strike';
import type { Target } from '../target';
import { EYE } from '../walker';
import { Plain } from './plain';

const ROW = spelldb.ignite;
/** What each bite takes, in blows, how long it burns and how often it bites, in seconds. */
export const WORTH = ROW.power / BLOW;
export const { long: LASTS, every: EVERY } = course('burning');
/** How far beside whoever is looked at the look may pass, and how far on another's page, where they stand a little elsewhere, in metres. */
const LOOSELY = 0.22;
const ABOUT = 0.6;
/** How long the fire takes to spring up, and what is left over once the last bite is due, in seconds. */
const SPRINGS = 0.9;
const OVER = 0.4;
/** Flames that spring up round one, and how many who burn are shown on another's page. */
const RING = 5;
const SHOWN = 4;
const NO_WAY = new Vector3();
const any = () => Math.random() - 0.5;

/** Whoever is looked at from `eye` along `way`, by number: the first that stands there, before any wall. */
export function seen(game: Game, eye: Vector3, way: Vector3, loosely: number, all = targets(game), far: number = ROW.range): number | null {
	const to = eye.clone().addScaledVector(way.clone().normalize(), far);
	const end = game.ground.struck(eye, to)?.at ?? to;
	return meets(game, eye, end, loosely, all.filter((e) => !Struck[e].fallen))?.e ?? null;
}

/** When one who burns is bitten: gives how many bites `dt` brings, with `next` seconds until the first. */
export function bites(next: number, dt: number): { many: number; next: number } {
	let many = 0;
	for (next -= dt; next <= 1e-6; next += EVERY) many++;
	return { many, next };
}

class Kindling implements Look {
	readonly meshes;
	/** Whom the player's own is meant for, chosen as it was begun. */
	marks: number | null = null;
	private readonly hand = new Plain(FIRE);
	private readonly motes = new Motes();
	private readonly look = fire(undefined, true);
	private readonly shape = flame();
	private readonly ring: Mesh[];
	private readonly burns: Mesh[];
	private springs: { e: number; of: Target; t: number } | null = null;
	private lit: { e: number; of: Target; left: number; own: boolean }[] = [];

	constructor(private readonly game: Game) {
		const flames = (n: number) =>
			Array.from({ length: n }, () => {
				const m = new Mesh(this.shape, this.look);
				m.frustumCulled = false;
				m.visible = false;
				return m;
			});
		[this.ring, this.burns] = [flames(RING), flames(SHOWN)];
		this.meshes = [...this.hand.meshes, this.motes.mesh, ...this.ring, ...this.burns];
	}

	looses(by: Caster, much: number): void {
		const { game } = this;
		this.hand.looses(by, much);
		const eye = by.foot.clone().setY(by.foot.y + EYE);
		const e = by.own ? this.marks : seen(game, eye, by.hand.clone().add(by.way).sub(eye), ABOUT);
		if (e === null || !Struck[e]) return;
		const of = Struck[e];
		this.springs = { e, of, t: 0 };
		this.lit = [...this.lit.filter((l) => l.of !== of), { e, of, left: LASTS, own: by.own }].slice(-SHOWN);
		for (let i = 0; i < 34; i++) {
			const a = Math.random() * Math.PI * 2;
			const [x, z] = [Math.sin(a), Math.cos(a)];
			this.motes.add(new Vector3(of.at.x + x * 0.35, of.at.y + Math.random() * 0.5, of.at.z + z * 0.35), new Vector3(x * 0.6 - z, 1.5 + Math.random() * 2.5, z * 0.6 + x), 0.4 + Math.random() * 0.6, 0.008 + Math.random() * 0.014, FIRE[Math.random() < 0.4 ? 0 : 1], 1.5);
		}
	}

	show(dt: number, now: number, by: Caster, much: number, high: number): Shine | null {
		const { burns, game, motes, ring } = this;
		const place = here(game);
		const there = ({ e, of }: { e: number; of: Target }) => Struck[e] === of && In[e] === place;
		let shine = this.hand.show(dt, now, by, much, high);
		this.lit = this.lit.filter((l) => (l.left -= dt) > 0 && there(l) && (!l.own || game.burning.all.has(l.of)));
		for (const m of burns) m.visible = false;
		this.lit.forEach(({ left, of, own }, i) => {
			const limb = of.limbs.find((l) => /chest|body/.test(l.name)) ?? of.limbs[0];
			if (!limb) return;
			const { a, b, r } = limb.follow();
			const at = a.clone().lerp(b, 0.5);
			if (dt && Math.random() < dt * 9) motes.add(at.clone().add(new Vector3(any(), any(), any()).multiplyScalar(0.4)), new Vector3(any() * 0.4, 0.7 + Math.random() * 0.8, any() * 0.4), 0.6 + Math.random() * 0.6, 0.006 + Math.random() * 0.009, FIRE[1]);
			// On the caster's own page they burn as all who are alight do.
			if (!own) {
				const size = (0.55 + r * 2) * Math.min(1, (LASTS - left) / OVER, left / OVER);
				burns[i].visible = size > 1e-3;
				burns[i].scale.setScalar(Math.max(1e-3, size));
				burns[i].position.copy(at).y -= 0.22 * size;
			}
			const lights = (0.5 + 0.08 * Math.sin(now * 17) + 0.06 * Math.sin(now * 31)) * Math.min(1, left);
			if (!shine || shine.much < lights) shine = { at, reach: 5, tint: FIRE[1], much: lights };
		});
		const up = this.springs;
		if (up && ((up.t += dt / SPRINGS) >= 1 || !there(up))) this.springs = null;
		ring.forEach((m, i) => {
			m.visible = !!this.springs;
			if (!this.springs) return;
			const { of, t } = this.springs;
			// It climbs round them from the ground and closes on the breast.
			const a = (i / RING) * Math.PI * 2 + t * 4;
			const [r, k] = [of.size * 0.32 * (1 - 0.7 * t), Math.min(1, Math.max(0, t * 1.5 - i * 0.08))];
			m.position.set(of.at.x + Math.sin(a) * r, of.at.y + k * (of.middle.y - of.at.y) * 0.9, of.at.z + Math.cos(a) * r);
			m.scale.setScalar(Math.max(1e-3, 0.95 * Math.sin(Math.min(1, t * 1.05) * Math.PI) ** 0.6));
		});
		motes.update(dt, high);
		if (this.springs) return { at: this.springs.of.middle, reach: 9, tint: FIRE[1], much: 2 * (1 - this.springs.t) ** 1.5 };
		return shine;
	}

	dispose(): void {
		this.hand.dispose();
		this.motes.mesh.geometry.dispose();
		this.motes.mesh.material.dispose();
		this.shape.dispose();
		this.look.dispose();
	}
}

export const ignite: Page<Kindling> = {
	fills: true,
	stands: false,
	look: (game) => new Kindling(game),
	does: (game, look) => {
		/** Whoever was lit, and how long until each is bitten, in seconds. */
		const all = new Map<Target, { e: number; next: number; worth: number }>();
		const finds = () => {
			const { camera } = game.stage;
			return seen(game, camera.position, camera.getWorldDirection(new Vector3()), LOOSELY);
		};
		return {
			no() {
				look.marks = finds();
				return look.marks === null ? 'news.unseen' : null;
			},
			looses({ power }) {
				const e = look.marks;
				const of = e === null ? undefined : Struck[e];
				const limb = e === null || !of ? undefined : trunk(e);
				if (e === null || !of || !limb || of.fallen) return;
				game.burning.kindle(of, limb, LASTS + OVER, undefined, true);
				// Lit again it burns as long anew, but does not bite the later for it.
				all.set(of, { e, next: all.get(of)?.next ?? EVERY, worth: WORTH * power });
			},
			update(dt) {
				for (const [of, one] of all) {
					if (Struck[one.e] !== of || of.fallen || !game.burning.all.has(of)) {
						all.delete(of);
						continue;
					}
					const { many, next } = bites(one.next, dt);
					one.next = next;
					const limb = many ? trunk(one.e) : undefined;
					if (limb) of.cut(limb, one.worth * many, NO_WAY, true);
				}
			},
		};
	},
};
