import { addComponent, addEntity, query, removeEntity } from 'bitecs';
import { Group, Matrix4, Mesh, Vector3, type Box3, type Material } from 'three';
import { isApple, skinned } from '../apples';
import { Asked } from '../asked';
import { catalogue, model, takes } from '../catalogue';
import { In, type Game, type System } from '../game';
import type { Room } from '../hamlet';
import { kept, local, putId, type Ask, type Ledger, type Placed } from '../ledger';
import { nameFor, type Pack, type Ref } from '../pack';
import { bulk, hide, lone, pick, show, walled, type Item } from '../things';
import { plain, SETS, trinket } from '../trinkets';
import { HAMLET, STEADS, indoors } from '../valley';
import { tally } from '../tally';
import { words } from '../words';

/** How near the eye a thing has to be to be taken, in metres, and how near the player a house to be looked into. */
const REACH = 2.2;
const NEAR = 30;

/** The component: each thing within a house of the village, by its entity: its house, each draw it is in, its box in the house's own metres as drawn, what it lies in and what lies in it, and the place it was put down in if it was. */
export const Thing: { at: number; key: string; house: string; parts: { mesh: Mesh; item: Item }[]; box: Box3; in: number | null; holds: number[]; placed?: Placed & { group: Group } }[] = [];

/** The thing looked at, as `game.thing` holds it: where it is and what it was in the template. */
export const told = (e: number) => {
	const { at, house, parts } = Thing[e];
	const [{ item, mesh }] = parts;
	const { x, y, z } = item.box.getCenter(new Vector3()).applyMatrix4(mesh.matrixWorld);
	return { at, house, id: item.id, name: item.name, x, y, z, in: Thing[e].in, within: Thing[e].holds, ...trinket(item.name) };
};

/** Every thing still within the village's houses. */
export const all = (game: Game) => Array.from(query(game.ecs, [Thing]), told);

/** The ledger the houses are drawn by now, and what is held aside for puts not yet answered. */
const now: { ledger: Ledger | null; aside: ReadonlyMap<Ref, number> } = { ledger: null, aside: new Map() };

/** What the player would put down in the thing looked at, and where: in that, or in what it lies in, at its first free place, of the first food carried that fits there. */
export function putting(pack: Pack, e: number | null, ledger = now.ledger, aside = now.aside): { ref: Ref; into: number; slot: number } | null {
	if (e === null || !Thing[e] || !ledger) return null;
	const into = trinket(Thing[e].parts[0].item.name).holds ? e : Thing[e].in;
	if (into === null || !Thing[into] || Thing[into].placed) return null;
	const { key, parts } = Thing[into];
	const stocked = catalogue().get(key);
	const id = parts[0].item.id;
	if (!stocked) return null;
	const used = new Set((ledger.diff.placed[key] ?? []).filter((p) => p.into === id).map((p) => p.slot));
	const free = stocked.slots.find((s) => s.into === id && !used.has(s.slot));
	if (!free) return null;
	for (const ref of Object.keys(SETS) as Ref[]) if (pack.count(ref) > (aside.get(ref) ?? 0) && takes(stocked, id, free.slot, ref)) return { ref, into, slot: free.slot };
	return null;
}

/** Each thing within the village's houses its own (`shared` is whether a zone may come to have them), which the player can look at, take what is worth having of, and put food down in what holds it. What is taken and put down goes through the ledger, the save's own or the zone's, and each house is drawn as it says. */
export function things(game: Game, rooms: Room[], shared = false): System {
	const { ecs, feet, pack, stage } = game;
	const { camera } = stage;
	const solo = local(kept(game.resumes));
	game.keeps.push((save) => {
		save.taken = structuredClone(solo.diff.taken);
		save.placed = structuredClone(solo.diff.placed);
		const { kept: waits } = asked;
		if (waits.length) save.asked = waits;
	});
	let ledger: Ledger = solo;
	now.ledger = solo;
	const asked = new Asked(pack, structuredClone(game.resumes?.asked));
	now.aside = asked.aside;
	/** Each house drawn, by its key: each of its things' parts by id, the entity of each there now, and the draw what is put down in it hangs from. */
	const houses = new Map<string, { at: number; parts: Map<number, { mesh: Mesh; item: Item }[]>; of: Map<number, number>; gone: Set<number>; host: Mesh }>();
	/** Each draw of each house, with the entity of each thing in it there now, by id. */
	const draws: { key: string; at: number; mesh: Mesh; items: Item[] }[] = [];
	/** What a thing put down is drawn as: one of its kind seen drawn, the catalogue's own if it is. */
	const looks = new Map<string, { mesh: Mesh; item: Item }>();
	let seen = 0;
	const [eye, way, from, to, there] = [new Vector3(), new Vector3(), new Vector3(), new Vector3(), new Vector3()];
	const back = new Matrix4();
	const hits: { key: string; item: Item; far: number; e: number }[] = [];

	const made = (key: string, at: number, parts: { mesh: Mesh; item: Item }[], box: Box3, placed?: Placed & { group: Group }) => {
		const e = addEntity(ecs);
		addComponent(ecs, e, Thing);
		addComponent(ecs, e, In);
		Thing[e] = { at, key, house: HAMLET[at].house, parts, box, in: null, holds: [], placed };
		In[e] = 'valley';
		return e;
	};

	/** Draws a house as the ledger has it: what was taken hidden, what came back shown, what was put down laid in its place. */
	function sync(key: string): void {
		const house = houses.get(key);
		const stocked = catalogue().get(key);
		if (!house || !stocked) return;
		const taken = new Set(ledger.diff.taken[key] ?? []);
		for (const [id, parts] of house.parts) {
			const e = house.of.get(id);
			if (taken.has(id) && e !== undefined) {
				for (const { mesh, item } of parts) hide(mesh.geometry, item);
				house.of.delete(id);
				house.gone.add(id);
				removeEntity(ecs, e);
			} else if (!taken.has(id) && e === undefined) {
				for (const { mesh, item } of parts) show(mesh.geometry, item);
				const box = parts[0].item.box.clone();
				for (const { item } of parts) box.union(item.box);
				house.of.set(id, made(key, house.at, parts, box));
				house.gone.delete(id);
			}
		}
		const wanted = new Map((ledger.diff.placed[key] ?? []).map((p) => [putId(p), p]));
		for (const [id, e] of house.of) {
			if (!Thing[e].placed || wanted.has(id)) continue;
			Thing[e].placed!.group.removeFromParent();
			Thing[e].parts[0].mesh.geometry.dispose();
			draws.splice(draws.findIndex((d) => d.mesh === Thing[e].parts[0].mesh), 1);
			house.of.delete(id);
			removeEntity(ecs, e);
		}
		for (const [id, one] of wanted) {
			const like = model(one.ref);
			const slot = stocked.slots.find((s) => s.into === one.into && s.slot === one.slot);
			const look = like && (looks.get(`#${like.id}`) ?? looks.get(plain(like.name)));
			if (house.of.has(id) || !slot || !look) continue;
			const { mesh, item } = look;
			const alone = lone(mesh.geometry, item);
			const shape = new Mesh(isApple(one.ref) ? skinned(alone, one.ref) : alone, mesh.material as Material);
			shape.position.copy(item.box.getCenter(new Vector3()).setY(item.box.min.y)).negate();
			const group = new Group();
			group.position.set(slot.x, slot.y, slot.z);
			group.rotation.y = ((one.slot * 2.4) % (Math.PI * 2)) - Math.PI;
			group.add(shape);
			house.host.add(group);
			group.updateMatrixWorld(true);
			const own: Item = { ...item, id, name: SETS[one.ref]! };
			const box = item.box.clone().applyMatrix4(new Matrix4().multiplyMatrices(group.matrix, shape.matrix));
			house.of.set(id, made(key, house.at, [{ mesh: shape, item: own }], box, { ...one, group }));
			draws.push({ key, at: house.at, mesh: shape, items: [own] });
		}
		for (const e of house.of.values()) [Thing[e].in, Thing[e].holds] = [null, []];
		for (const [id, e] of house.of) {
			const into = Thing[e].placed?.into ?? stocked.things.get(id)?.in ?? null;
			const holder = into === null ? undefined : house.of.get(into);
			if (holder === undefined) continue;
			Thing[e].in = holder;
			Thing[holder].holds.push(e);
		}
	}

	function ask(change: Ask, ref: Ref): void {
		if (game.apart || (tally.counts && ledger === solo)) return void pack.news.push(words('online.apart'));
		asked.ask(ledger, change, ref);
		if (ledger === solo) answered();
	}

	function answered(): void {
		asked.hears(ledger);
		for (const change of ledger.heard()) {
			if ('reset' in change) for (const key of houses.keys()) sync(key);
			else sync(change.house);
		}
	}

	return () => {
		const wanted = game.ledger ?? solo;
		if (wanted !== ledger) {
			asked.hears(ledger);
			asked.parts();
			ledger = now.ledger = wanted;
			if (wanted !== solo) asked.settles(wanted.diff);
			ledger.heard();
			for (const key of houses.keys()) sync(key);
		}
		// Alone, nobody will ever tell.
		if (!shared && ledger === solo) asked.settles(null);
		let grew = false;
		for (; seen < rooms.length; seen++, grew = true) {
			const { at, draws: some } = rooms[seen];
			const key = STEADS[at];
			const house = { at, parts: new Map<number, { mesh: Mesh; item: Item }[]>(), of: new Map<number, number>(), gone: new Set<number>(), host: some[0].mesh };
			houses.set(key, house);
			for (const { mesh, items } of some) {
				draws.push({ key, at, mesh, items });
				for (const item of items) {
					if (!looks.has(plain(item.name))) looks.set(plain(item.name), { mesh, item });
					looks.set(`#${item.id}`, { mesh, item });
					if (!house.parts.has(item.id)) house.parts.set(item.id, []);
					house.parts.get(item.id)!.push({ mesh, item });
					house.gone.add(item.id);
				}
			}
		}
		// What was put down waits on one of its kind to be drawn as.
		if (grew) for (const key of houses.keys()) sync(key);
		answered();
		const [lifts, puts] = [game.lifts, game.puts];
		[game.lifts, game.puts] = [false, false];
		const { hands } = game;
		const free = game.awake && !game.menu && game.life.dead === null && !game.rides && !game.carries && !hands.touch && !hands.holding && !hands.gathers && !hands.works;
		game.thing = null;
		if (!free) return;
		camera.getWorldPosition(eye);
		camera.getWorldDirection(way);
		let first: { key: string; item: Item; far: number; e: number } | null = null;
		hits.length = 0;
		for (const { key, at, mesh, items } of draws) {
			if (Math.hypot(HAMLET[at].x - feet.x, HAMLET[at].z - feet.z) > NEAR) continue;
			const house = houses.get(key)!;
			back.copy(mesh.matrixWorld).invert();
			from.copy(eye).applyMatrix4(back);
			to.copy(way).transformDirection(back);
			const hit = pick(items, from, to, REACH, house.gone);
			const e = hit ? house.of.get(hit.item.id) : undefined;
			if (!hit || e === undefined) continue;
			there.copy(eye).addScaledVector(way, hit.far);
			if ((indoors(at, there.x, there.z) && indoors(at, eye.x, eye.z) === false) || walled(HAMLET[at].walls, eye, there)) continue;
			const one = { key, item: hit.item, far: hit.far, e };
			hits.push(one);
			if (!first || hit.far < first.far) first = one;
		}
		// What stands within what is met first is what is looked at, as fruit on a shelf or in a bowl.
		if (!first) return;
		game.thing = first.e;
		let least = bulk(Thing[first.e]);
		for (const one of hits) if (one.key === first.key && bulk(Thing[one.e]) < least && Thing[first.e].box.containsPoint(Thing[one.e].box.getCenter(there))) [game.thing, least] = [one.e, bulk(Thing[one.e])];
		const e = game.thing;
		const { key, parts } = Thing[e];
		const ref = Thing[e].placed?.ref ?? trinket(parts[0].item.name).ref;
		if (lifts && ref) {
			if (!pack.fits(ref)) return void pack.news.push(words('news.no_room', { item: nameFor(ref) }));
			ask({ house: key, take: parts[0].item.id }, ref);
		} else if (puts) {
			const to = putting(pack, e, ledger, asked.aside);
			if (to) ask({ house: key, put: { into: Thing[to.into].parts[0].item.id, slot: to.slot, ref: to.ref } }, to.ref);
		}
	};
}
