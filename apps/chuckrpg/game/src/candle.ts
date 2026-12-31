import { Group, Mesh, Quaternion, Vector3, type BufferGeometry, type Material } from 'three';
import { lathe } from './lathe';
import type { Part } from './parts';
import { Builder, Tile } from './room';
import { casts } from './shadow';
import { tumble, type Tumbling } from './tumble';
import type { Footing } from './walker';

/** How long the wax of each is that has burnt so far, in metres. */
export const BURNT = [0.11, 0.075, 0.045];
/** How high a candlestick holds its wax, how thick that is, and how far the flame is above it, in metres. */
const CUP = 0.124;
const WAX = 0.021;
const WICK = 0.008;
/** Radius and height of the candlestick from its foot up, in metres. */
const STICK = [[0.045, 0], [0.07, 0.012], [0.07, 0.021], [0.062, 0.014], [0.027, 0.019], [0.012, 0.034], [0.01, 0.056], [0.022, 0.068], [0.022, 0.074], [0.01, 0.086], [0.014, 0.108], [0.035, 0.121], [0.035, 0.128], [0.02, 0.126]];
/** Where wax has run down: which way, in turns, how far out, from how high, as a share of what is left, and how long, in metres. */
const RUNS = [[0.02, 0.019, 1, 0.05], [0.2, 0.019, 0.98, 0.028], [0.33, 0.018, 1, 0.065], [0.55, 0.019, 0.97, 0.036], [0.74, 0.019, 1, 0.056], [0.88, 0.018, 0.96, 0.022], [0.12, 0.034, 0, 0.026], [0.62, 0.034, 0, 0.018]];

/** How high the flame of a candle is over what it stands on. */
export const tall = (long: number): number => CUP + long + WICK;

/** A candle's flame. All that is of wax above the origin is drawn as one. */
export const tongue = (): BufferGeometry => lathe(new Builder(), { outline: [[0, 0.001], [0.0075, 0.008], [0.0095, 0.017], [0.0065, 0.033], [0, 0.056]], round: 7, tile: Tile.bone }).build();

type Edge = number[][];
const raised = (outline: Edge, by: number): Edge => outline.map(([r, y]) => [r, y + by]);
const stick = (b: Builder, down: number) => lathe(b, { outline: raised(STICK, down), round: 10, tile: Tile.steel });
const wick = (b: Builder, y: number) => b.box(0, y - 0.006, 0, 0.003, 0.016, 0.003, Tile.timber);
/** What has run over the cup, and the top of one. */
const SPILT = [[0.036, 0.002], [0.032, 0.008], [WAX, 0.012]];
const top = (long: number): Edge => [[WAX - 0.001, long - 0.006], [WAX - 0.005, long], [0, long - 0.005]];

/** A candle in its stick, from its flame at the origin down. */
export function candle(long: number): BufferGeometry {
	const cup = CUP - tall(long);
	const b = stick(new Builder(), -tall(long));
	lathe(b, { outline: raised([...SPILT, ...top(long)], cup), round: 8, tile: Tile.bone });
	for (const [turn, out, high, run] of RUNS) {
		const l = high ? Math.min(run, long * 0.85) : run;
		const drop = lathe(new Builder(), { outline: [[0, -l], [0.0058, -l + 0.006], [0.0034, -l * 0.5], [0.0045, 0], [0, 0.003]], round: 5, tile: Tile.bone });
		b.paste(drop, new Vector3(Math.cos(turn * Math.PI * 2) * out, cup + (high ? long * high - 0.004 : 0.004), Math.sin(turn * Math.PI * 2) * out), turn * 7);
	}
	return wick(b, -WICK).build();
}


/** What a candle breaks into: its stick, with the wax in its cup, and its wax in two. */
export function bits(long: number): Part[] {
	const snap = long * 0.55;
	const made = [
		lathe(stick(new Builder(), 0), { outline: raised([...SPILT, [0, 0.009]], CUP), round: 8, tile: Tile.bone }),
		lathe(new Builder(), { outline: raised([[0, 0.012], [WAX, 0.012], [WAX, snap - 0.003], [WAX * 0.6, snap + 0.004], [0, snap]], CUP), round: 8, tile: Tile.bone }),
		wick(lathe(new Builder(), { outline: raised([[0, snap + 0.004], [WAX * 0.5, snap + 0.006], [WAX, snap], ...top(long)], CUP), round: 8, tile: Tile.bone }), CUP + long),
	];
	return made.map((b, i) => {
		const shape = b.build();
		shape.computeBoundingBox();
		const { min, max } = shape.boundingBox!;
		const half = max.clone().sub(min).multiplyScalar(0.5);
		const y = (min.y + max.y) / 2;
		shape.translate(0, -y, 0);
		// A stick lies on the edges of its foot and its cup.
		if (!i) half.x = 0.052;
		return { shape, at: new Vector3(0, y, 0), turn: 0, half };
	});
}

/** Bits that can be about at once, and how long one lies and takes to sink away, in seconds. */
const MOST = 48;
const LIES = 25;
const SINKS = 1.5;

const UP = new Vector3(0, 1, 0);

type Piece = Tumbling & { mesh: Mesh; half: Vector3; age: number };

/** Candles and bottles that were knocked down: each bit falls, lies and sinks away. */
export class Stubs {
	readonly group = new Group();
	readonly pieces: Piece[] = [];

	constructor(
		private readonly level: Pick<Footing, 'collide' | 'ground'>,
		private readonly look: Material,
	) {}

	/** Breaks one that stood at `foot`, struck by what goes `way`. All of them stand by walls, so it comes back off that and falls where it is seen. */
	scatter(of: Part[], foot: Vector3, way: Vector3): void {
		for (const { shape, at, turn, half } of of) {
			const mesh = casts(new Mesh(shape, this.look));
			const some = () => Math.random() - 0.5;
			const speed = way.clone().setY(0).normalize().multiplyScalar(-1.3 - Math.random() * 0.4).add(new Vector3(some(), 1.3 + Math.random() * 0.6, some()));
			this.pieces.push({ mesh, half, age: Math.random() * 3, at: foot.clone().add(at), turn: new Quaternion().setFromAxisAngle(UP, turn), speed, spin: new Vector3(some(), some() * 0.5, some()).multiplyScalar(16), state: 'flying' });
			this.group.add(mesh);
		}
		for (const p of this.pieces.splice(0, this.pieces.length - MOST)) p.mesh.removeFromParent();
		this.pose();
	}

	/** What some lay on may be gone. */
	stir(): void {
		for (const p of this.pieces) if (p.state === 'lying' && p.age < LIES) p.state = 'flying';
	}

	update(dt: number): void {
		for (const p of [...this.pieces]) {
			p.age += dt;
			if (p.state !== 'lying') tumble(p, p.half, 0.002, dt, this.level);
			else if (p.age > LIES) p.at.y -= (dt / SINKS) * 0.12;
			if (p.age < LIES + SINKS) continue;
			p.mesh.removeFromParent();
			this.pieces.splice(this.pieces.indexOf(p), 1);
		}
		this.pose();
	}

	private pose(): void {
		for (const { mesh, at, turn } of this.pieces) {
			mesh.position.copy(at);
			mesh.quaternion.copy(turn);
		}
	}
}
