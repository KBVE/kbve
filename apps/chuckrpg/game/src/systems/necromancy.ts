import { Vector3, type Object3D } from 'three';
import { FULL } from '../draw';
import { heaped } from '../eyed';
import { part } from '../figures';
import { Enemy, Side, bodies, seen, type Game } from '../game';
import { sworded } from '../ally';
import { PORTRAIT, printed } from '../pack';
import type { Heap } from '../props';
import { THRALL, arm, home, muster, sheds, thrall } from './foes';
import { words } from '../words';

/** How much blood a skeleton drinks before it can be woken, in cubic metres. */
export const THIRST = FULL * 0.6;
/** How near its middle blood has to come down for it to drink, and how far off it is looked for, in metres. */
const DRINKS = 0.85;
const NEAR = 3;
/** How far from the eye a fallen one can be, in metres, and how near the middle of the view, as a cosine. */
const REACH = 3.1;
const SEEN = 0.93;

/** A dead skeleton: bones in a heap, or one that has fallen, by its number. */
export interface Bones {
	id: string;
	at: Vector3;
	heap?: Pick<Heap, 'id' | 'x' | 'z' | 'which' | 'turn'>;
	e?: number;
}

const heapOf = (heap: NonNullable<Bones['heap']>): Bones => ({ id: heap.id, at: new Vector3(heap.x, 0.12, heap.z), heap });
const fallen = (game: Game): Bones[] => bodies(game).filter((e) => Enemy[e].fallen && Enemy[e].kind === 'skeleton').map((e) => ({ id: `${home(e)} fallen`, at: Enemy[e].middle, e }));

/** The dead skeleton the player looks at, near enough to be given something. */
export function bones(game: Game): Bones | null {
	if (game.outside || game.realm.in) return null;
	const { camera } = game.stage;
	const look = camera.getWorldDirection(new Vector3());
	const on = ({ at }: Bones) => at.clone().sub(camera.position).normalize().dot(look);
	const [body] = fallen(game).filter((b) => b.at.distanceTo(camera.position) < REACH && on(b) > SEEN && seen(game, b.at.clone().lerp(camera.position, 0.12))).sort((a, b) => on(b) - on(a));
	if (body) return body;
	const heap = heaped(camera.position, look, game.warren.heaps(game.feet, NEAR), (at) => seen(game, at));
	return heap && heapOf(heap);
}

/** How much of what it needs a skeleton has drunk, 0 to 1. */
export const fed = (game: Game, { id }: Bones): number => Math.min(1, (game.fed.get(id) ?? 0) / THIRST);

/** Has the nearest dead skeleton drink blood that comes down at `at`. */
export function feed(game: Game, at: Vector3, volume: number): void {
	const off = (b: Bones) => Math.hypot(b.at.x - at.x, b.at.z - at.z);
	const [on] = [...fallen(game), ...game.warren.heaps(at, DRINKS).map(heapOf)].filter((b) => off(b) < DRINKS && Math.abs(b.at.y - at.y) < DRINKS).sort((a, b) => off(a) - off(b));
	if (!on) return;
	const was = fed(game, on);
	game.fed.set(on.id, (game.fed.get(on.id) ?? 0) + volume);
	if (was < 1 && fed(game, on) === 1) game.pack.news.push(game.pack.count(PORTRAIT) ? words('news.bones_fed') : words('news.bones_face'));
}

/** What the player looks at and could do for the dead: feed it, or give it the face it needs to get up. */
export function rite(game: Game): { bones: Bones; fed: number; gives: boolean } | null {
	if (game.carries || game.hands.gathers || thrall(game) !== null || game.rising.has(THRALL)) return null;
	const on = bones(game);
	if (!on) return null;
	const [much, face] = [fed(game, on), game.pack.count(PORTRAIT) > 0];
	return much || face ? { bones: on, fed: much, gives: face && much === 1 } : null;
}

/** What is drawn of it. */
export const drawnOf = ({ chambers }: Game, { e, heap }: Bones): Object3D[] => (heap ? chambers.heap(heap.id) : [part(Enemy[e!].figure, 'body')]);

/** Gives a dead skeleton a portrait, and it gets up as the player's own. */
export function wake(game: Game, { id, at, e, heap }: Bones): void {
	const { chambers, dead, feet, pack, rising, soaked, stage, warren } = game;
	const there = heap ? warren.heaps(feet, NEAR).some((h) => h.id === heap.id) : Enemy[e!]?.fallen;
	const face = there && pack.part(PORTRAIT);
	if (!face) return;
	game.fed.delete(id);
	const made = muster(game, { id: THRALL, kind: 'skeleton', at: { x: at.x, z: at.z }, yaw: Math.atan2(feet.x - at.x, feet.z - at.z), gone: 0, print: printed(face) }, 'ally');
	const sword = sworded(pack.kept, THRALL);
	if (sword) arm(game, made.foe, sword);
	made.foe.figure.visible = made.outline.visible = false;
	const body = part(made.foe.figure, 'body');
	const floor = new Vector3(at.x, made.foe.at.y, at.z);
	const heaped = heap ? dead.raise(heap.which, floor, heap.turn, body) : dead.rouse(part(Enemy[e!].figure, 'body'), floor, body);
	if (heap) {
		chambers.stir(heap.id);
		heaped.mesh.name = heap.id;
		heaped.mesh.material = soaked.look(heap.id) ?? heaped.mesh.material;
	} else {
		sheds(game, e!);
		game.claims.push(e!);
	}
	stage.world.add(heaped.mesh);
	rising.set(THRALL, { made, heap: heaped, side: 'ally' });
}

/** Whether an ally is one that was woken. */
export const woken = (e: number) => Side[e] === 'ally' && home(e) === THRALL;
