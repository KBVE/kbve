import { Vector3 } from 'three';
import type { Spray } from './blood';
import type { Target } from './target';
import type { Piece, Remains } from './sever';
import { CASTS, casts } from './shadow';
import type { Footing } from './walker';

/** How many pieces lie about before the one furthest from the player goes, and how far off one is still drawn and still throws a shadow, in metres. */
export const MOST = 72;
const DRAWN = 70;
const SHADES = 30;
/** How long a stump spurts, in seconds, and how much at first, in cubic metres a second. */
const SPURTS = 4;
const RATE = 5e-4;
/** How near the middle of the view a piece must be to be meant, as the cosine of the angle. */
const SEEN = 0.9;
/** Thicker than this at the cut, a piece is too big to pick up, in metres. */
const HELD = 0.15;
/** A drop from a stump. */
const DROP = 1.2e-5;

interface Stump {
	foe: Target;
	remains: Remains;
	cut: number;
	left: number;
	owed: number;
}

/** What comes off bodies, and what runs out of where it was. */
export class Gore {
	private readonly pieces: { foe: Target; piece: Piece; left: number; owed: number; shades: boolean }[] = [];
	private stumps: Stump[] = [];
	private readonly by = new Vector3();

	constructor(
		private readonly world: { add(o: Piece['figure']): unknown },
		private readonly spray: Spray,
		private readonly level: Footing,
	) {}

	get count(): number {
		return this.pieces.length;
	}

	/** Takes what is past `cut` off `foe`, sent flying at `fly`, in metres a second. */
	sever(foe: Target, remains: Remains, cut: number, fly: Vector3): void {
		if (cut < 0) return;
		const { at, way } = remains.end(cut);
		// Clear of what it came off, the heavier the further.
		const piece = remains.sever(cut, foe.gone, fly.clone().addScaledVector(way, remains.seams.cuts[cut].r < 0.09 ? 0.6 : 1.8), this.level);
		const under = new Set<object>();
		remains.body.skeleton.getBoneByName(remains.seams.cuts[cut].bone)!.traverse((o) => under.add(o));
		foe.blood.part((m, p) => under.has(m.on) && p.sub(at).dot(way) > 0, piece.figure, piece.skin);
		foe.lose(cut, fly);
		this.world.add(casts(piece.figure));
		this.pieces.push({ foe, piece, left: foe.bleeds ? 1.5 : 0, owed: 0, shades: true });
		if (this.pieces.length > MOST) this.clear();
		if (!foe.bleeds) return;
		// A stump cut again further in bleeds from there.
		this.stumps = this.stumps.filter((s) => s.foe !== foe || !remains.beyond(cut, s.cut));
		this.stumps.push({ foe, remains, cut, left: SPURTS, owed: 0 });
		this.spray.shed(at, way.multiplyScalar(1.4).addScaledVector(fly, 0.4), 1.2, 4e-4);
	}

	/** Takes away the piece furthest from the player, or the oldest of those as far: not the last to come off, nor one that is carried. */
	private clear(): void {
		let [most, n] = [-1, 0];
		this.pieces.slice(0, -1).forEach(({ piece }, i) => {
			const far = piece.end.distanceTo(this.by);
			if (!piece.carried && far > most) [most, n] = [far, i];
		});
		this.pieces.splice(n, 1)[0].piece.dispose();
	}

	/** Takes away all that came off `foe`, which wears the same blood and cannot outlast it. */
	forget(foe: Target): void {
		this.stumps = this.stumps.filter((s) => s.foe !== foe);
		for (let i = this.pieces.length - 1; i >= 0; i--) if (this.pieces[i].foe === foe) this.pieces.splice(i, 1)[0].piece.dispose();
	}

	/** The piece nearest the middle of the view, of those within `reach` of the eye. */
	ahead(eye: Vector3, look: Vector3, reach: number): Piece | null {
		const to = new Vector3();
		let [best, most]: [Piece | null, number] = [null, SEEN];
		for (const { piece } of this.pieces) {
			const [a, b] = piece.ends;
			const far = to.copy(a).lerp(b, 0.5).sub(eye).length();
			const on = to.dot(look) / far;
			if (!piece.carried && piece.r < HELD && far < reach && on > most) [best, most] = [piece, on];
		}
		return best;
	}

	/** Whether anything that came off `foe` is within `far` of someone: it wears the body's skin, so the body must stay. */
	near(foe: Target, at: { x: number; z: number }, far: number): boolean {
		return this.pieces.some(({ foe: f, piece: { end } }) => f === foe && Math.hypot(end.x - at.x, end.z - at.z) < far);
	}

	/** Lets what rested on something that is gone fall. */
	stir(lo: Vector3, hi: Vector3): void {
		for (const { piece } of this.pieces) piece.stir(lo, hi);
	}

	/** `by` is where the player is. */
	update(dt: number, by: { x: number; y: number; z: number }): void {
		this.by.set(by.x, by.y, by.z);
		for (const s of this.stumps) {
			s.left -= dt;
			const beat = 0.35 + 0.65 * Math.max(0, Math.sin(s.left * 11)) ** 2;
			const strong = Math.max(0, s.left / SPURTS);
			s.owed += RATE * strong * beat * dt;
			if (s.owed < DROP) continue;
			const { at, way } = s.remains.end(s.cut);
			this.spray.shed(at.addScaledVector(way, 0.02), way.multiplyScalar(0.4 + 2.2 * strong * beat), 0.35, s.owed);
			s.owed = 0;
		}
		this.stumps = this.stumps.filter((s) => s.left > 0);
		for (const p of this.pieces) {
			p.piece.update(dt);
			const far = p.piece.carried ? 0 : p.piece.end.distanceTo(this.by);
			p.piece.figure.visible = far < DRAWN;
			if (far < SHADES !== p.shades) {
				p.shades = !p.shades;
				p.piece.figure.traverse((o) => o.layers[p.shades ? 'enable' : 'disable'](CASTS));
			}
			p.left -= dt;
			if (p.left <= 0) continue;
			p.owed += RATE * 0.5 * dt;
			if (p.owed < DROP) continue;
			this.spray.shed(p.piece.end, p.piece.out.multiplyScalar(0.6), 0.5, p.owed);
			p.owed = 0;
		}
	}
}
