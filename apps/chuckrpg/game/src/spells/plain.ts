import { Vector3 } from 'three';
import type { Caster, Look, Shine } from '../book';
import { Cards } from '../cards';
import { Motes, Orb, type Shades } from '../sorcery';

/** How long its light is seen once it is let go, in seconds. */
const FADES = 0.5;
const any = () => Math.random() - 0.5;

/** The least a spell looks: a ball of its light in the hand, stars drawn in to it, and a burst of them. */
export class Plain implements Look {
	readonly meshes;
	protected readonly orb: Orb;
	protected readonly motes = new Motes();
	protected readonly cards = new Cards(120);
	private left = 0;

	constructor(protected readonly shades: Shades) {
		this.orb = new Orb(shades);
		this.meshes = [this.orb.mesh, this.motes.mesh, this.cards.mesh];
	}

	looses({ hand, way }: Caster, much: number): void {
		this.left = 1;
		for (let i = 0; i < 24 * much; i++) {
			const goes = new Vector3(any(), any(), any()).multiplyScalar(3).addScaledVector(way.clone().normalize(), 2);
			if (i % 2) this.motes.add(hand, goes, 0.3 + Math.random() * 0.4, 0.006 + Math.random() * 0.01, this.shades[0]);
			else this.cards.add('star', hand, goes, 0.4 + Math.random() * 0.4, 0.05 + Math.random() * 0.05, this.shades[i % 4 ? 0 : 1], { drag: 1.5 });
		}
		this.cards.add('glow', hand, new Vector3(), 0.3, 0.7, this.shades[1], { grows: 1.8 });
	}

	show(dt: number, now: number, { hand }: Caster, much: number, high: number): Shine | null {
		const waver = 1 + 0.06 * Math.sin(now * 23) + 0.04 * Math.sin(now * 37);
		this.orb.at(hand, 0.07 * much * waver);
		if (much > 0 && much < 1 && Math.random() < dt * 40) {
			const off = new Vector3(any(), any(), any()).setLength(0.28);
			const tint = this.shades[Math.random() < 0.5 ? 0 : 1];
			if (Math.random() < 0.5) this.motes.add(hand.clone().add(off), off.clone().multiplyScalar(-3), 0.3, 0.005 + 0.006 * Math.random(), tint);
			else this.cards.add('star', hand.clone().add(off), off.clone().multiplyScalar(-2.6), 0.34, 0.03 + 0.035 * Math.random(), tint, { grows: 0.5 });
		}
		this.left = Math.max(0, this.left - dt / FADES);
		this.motes.update(dt, high);
		this.cards.update(dt);
		const light = Math.max(this.left * 1.4, much * waver);
		return light > 0 ? { at: hand, reach: 6, tint: this.shades[1], much: light } : null;
	}

	dispose(): void {
		for (const { geometry, material } of [this.orb.mesh, this.motes.mesh, this.cards.mesh]) {
			geometry.dispose();
			material.dispose();
		}
	}
}
