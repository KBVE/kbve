import { addComponent, addEntity, removeEntity } from 'bitecs';
import { Color, Frustum, Matrix4, Mesh, NoColorSpace, Sphere, Vector3, type Object3D, type ShaderMaterial, type SkinnedMesh } from 'three';
import { Coat } from '../blood';
import { Longbow, quiver } from '../bow';
import { part } from '../figures';
import { Foe, GIRTH } from '../foe';
import { here, Body, Bulk, Carries, Enemy, Hunts, bulks, In, Side, Struck, bodies, foes, those, type Game, type System } from '../game';
import { GOES, Haunts, LEAVES, archer, quiverful, type Dweller } from '../haunts';
import { heading } from '../heading';
import { put, scraps, theirs } from '../leavings';
import { off } from '../loot';
import { toggle } from '../menu';
import { ARROW, BOW, Pack, STARTS, bonus, cuts, own, tint, type Ref, type Some } from '../pack';
import { COMPANY, THRALL, arrayed, sworded } from '../ally';
import { belongings, outfit } from '../belongings';
import { POISE, TOUGH, rival } from '../rival';
import { surface } from '../psx';
import { FRIENDS, STRANGERS, lookOf, type Seeming } from '../looks';
import { Remains, lost } from '../sever';
import { casts, ghost } from '../shadow';
import { painting } from '../painting';
import { raids } from '../raid';
import { foe as laid } from '../sources';
import { swordPage } from '../sword';
import { RADIUS, beside } from '../walker';
import { crowd } from './crowd';
import { strays } from './strays';

/** Who each foe is in the dungeon's own count. */
const Home: string[] = [];
export const home = (e: number): string => Home[e];
/** A body standing or lying, with its arms out. */
const SIZE = 1.5;
export { COMPANY, THRALL };
/** How near the player one of theirs may stand, in metres. */
const ROOM = 0.6;
/** Those of the camp who come when they are called, and go again. */
export const CAMP = ['camp 0', 'camp 1'];
/** Those raised from the dead, who are numbered as they come. */
export const RAISED = 'risen ';
/** Whether one only stays a while: they are not talked to, gather nothing and are not saved. */
export const called = (e: number): boolean => CAMP.includes(Home[e]) || !!Home[e]?.startsWith(RAISED);

/** The shape of a quiver, which all have. */
let slung: Mesh['geometry'] | null = null;
let steel: ReturnType<typeof swordPage> | null = null;
const STEEL = () => (steel ??= swordPage());

/** Someone with a body, who is not yet among the rest. */
export interface Made {
	who: Dweller;
	foe: Foe;
	body: Remains;
	outline: SkinnedMesh;
}

/** The face of someone who has none of their own by name. */
export function faced({ looks }: Game, id: string, side: 'foe' | 'ally'): Seeming {
	const at = COMPANY.indexOf(id);
	return side === 'ally' ? looks.get(`friend ${at < 0 ? lookOf(id, FRIENDS) : at}`)! : looks.get(`stranger ${lookOf(id, STRANGERS)}`)!;
}

/** Within how long each begins to breathe, in seconds. */
const BREATH = 4;

export function muster(game: Game, who: Dweller, side: 'foe' | 'ally' = 'foe', wears?: Pack[], look = who.kind === 'bandit' ? faced(game, who.id, side) : undefined): Made {
	const { fights, figures, ground, hands } = game;
	const kind = game.kinds[who.kind];
	const blood = new Coat();
	const figure = figures.copy('body', blood, undefined, look?.skin ?? kind.skin);
	if (look?.size) figure.scale.set(...look.size);
	const outline = ghost(figures.outline, figure);
	game.stage.world.add(figure, outline);
	const foe = new Foe(figure, figures.clip('idle'), blood, figures.clip('walk'), fights);
	foe.clench(hands.left.fist, hands.right.fist);
	foe.level = ground;
	foe.kind = who.kind;
	foe.scouts = who.id === THRALL;
	if (rival(who.id)) [foe.tough, foe.hexes, foe.poise] = [TOUGH, true, POISE];
	if (who.print !== undefined) foe.don(casts(new Mesh(painting(who.print), game.stuff)), who.print);
	foe.at.set(who.at.x, 0, who.at.z);
	foe.at.y = ground.ground(foe.at, GIRTH, 0);
	figure.rotation.y = heading(who.yaw);
	const body = new Remains(part(figure, 'body'), look?.body ?? kind.body, kind.inside, { mesh: outline, anatomy: look?.outline ?? kind.outline }, look?.look);
	clothe(game, body, foe, ...(wears ?? (side === 'ally' ? arrayed(game.pack.kept, who.id) : [belongings(who.kind, who.id)])));
	if (who.health) for (const l of foe.limbs) l.health = who.health[l.name] ?? l.health;
	foe.without(who.gone);
	body.show(foe.gone);
	// Each is somewhere else in the same breath.
	foe.update(Math.random() * BREATH, game.stage.camera.position);
	return { who, foe, body, outline };
}

/** How dark a necromancer's clothes and hair are. */
const MURK = new Color(0.3, 0.24, 0.3);

/** Puts on someone what they carry to be worn. Only a person's own skin is left out under it: a skeleton's is its bones. */
export function clothe({ figures }: Game, body: Remains, foe: Foe, ...carries: Pack[]): void {
	const on = outfit(...carries);
	const { worn, covers } = figures.clothe(body.body, on, foe.blood, body.look);
	foe.armour = on.reduce((all, ref) => all + bonus(ref, 'armor'), 0);
	if (foe.hexes) for (const { mesh } of worn) (mesh.material as ShaderMaterial).uniforms.uTint.value.multiply(MURK);
	body.dress(worn, foe.kind === 'bandit' ? covers : new Set());
}

/** Has a sword look and cut as one of its kind does. */
export function wield(foe: Foe, ref: Ref): void {
	foe.cuts = cuts(ref);
	(foe.sword?.mesh as Mesh<Mesh['geometry'], ShaderMaterial> | undefined)?.material.uniforms.uTint.value.setHex(tint(ref), NoColorSpace);
}

/** Has what one of the player's company wears and wields show on them, and tell in a fight. */
export function equip(game: Game, e: number): void {
	const { kept } = game.pack;
	clothe(game, Body[e], Enemy[e], ...arrayed(kept, home(e)));
	const foe = Enemy[e];
	const ref = sworded(kept, home(e));
	if (!ref) return;
	if (foe.sword) return wield(foe, ref);
	// The torch goes over to the left hand.
	game.brands.shifts(foe);
	arm(game, foe, ref);
}

/** Puts someone among the rest, where all can see and strike them. */
export function enlist({ ecs }: Game, { who, foe, body }: Made, side: 'foe' | 'ally' = 'foe'): number {
	const e = addEntity(ecs);
	addComponent(ecs, e, Enemy);
	addComponent(ecs, e, Body);
	addComponent(ecs, e, Side);
	addComponent(ecs, e, Struck);
	addComponent(ecs, e, In);
	addComponent(ecs, e, Bulk);
	Enemy[e] = Struck[e] = foe;
	Bulk[e] = { at: foe.at, r: GIRTH, weight: 1 };
	Body[e] = body;
	Side[e] = side;
	In[e] = 'dungeon';
	Home[e] = who.id;
	return e;
}

/** Puts one who lives in the dungeon there, with the bow some have. */
export function dwells(game: Game, who: Dweller): number {
	const e = spawn(game, who);
	if (!archer(who.id) || lost(who.gone, 'hand_l')) return e;
	const bow = new Longbow(game.arrows.mesh.material as ShaderMaterial);
	casts(bow.mesh);
	Enemy[e].string(bow, game.hands.left.grip.matrix);
	Enemy[e].sling(casts(new Mesh((slung ??= quiver()), game.arrows.mesh.material)), quiverful(who.id));
	return e;
}

/** Takes a body with all it wears from one place to another. */
export function send(game: Game, e: number, from: Pick<Object3D, 'children'>, to: Pick<Object3D, 'add'>, place: (typeof In)[number]): void {
	In[e] = place;
	moves(Enemy[e], from, to);
	Enemy[e].level = game.lies[place].ground;
}

/** The same for one who is not yet among the rest. */
export function moves({ figure }: Foe, from: Pick<Object3D, 'children'>, to: Pick<Object3D, 'add'>): void {
	const { skeleton } = figure.getObjectByProperty('isSkinnedMesh', true) as SkinnedMesh;
	for (const o of from.children.filter((o) => o === figure || (o as SkinnedMesh).skeleton === skeleton)) to.add(o);
}

const spawn = (game: Game, who: Dweller, side?: 'foe' | 'ally') => enlist(game, muster(game, who, side), side);

/** Someone as they are now. */
function dweller(e: number): Dweller {
	const foe = Enemy[e];
	return { id: Home[e], kind: foe.kind, at: { x: foe.at.x, z: foe.at.z }, yaw: heading(foe.figure.rotation.y), gone: foe.gone, health: Object.fromEntries(foe.limbs.map((l) => [l.name, l.health])), ...(foe.print !== null && { print: foe.print }) };
}

export function remove(game: Game, e: number): Dweller {
	sheds(game, e, falls(e));
	return goes(game, e);
}

/** Shuts the bag of a body that goes: what is in the hand stays the player's, and nothing is put there any more. */
export function shuts(game: Game, e: number): void {
	const other = game.menu?.with;
	if (other?.dead && other.pack === Carries[e]) toggle(game);
}

/** Lays what the player put on a body where it lies, or `all` that is on it. */
export function sheds(game: Game, e: number, all = false): void {
	shuts(game, e);
	const { at, middle } = Struck[e];
	for (const some of all ? borne(e) : Carries[e] ? put(Carries[e]) : []) {
		const { ref, print, wear, sigil } = some;
		for (let n = scraps(Carries[e], some); n > 0; n--) game.lies[In[e]].drops.lay(ref, { x: middle.x, y: at.y, z: middle.z }, print, wear, sigil, undefined, 1, Carries[e].pile);
	}
}

/** Has a body that another player got up have nothing any more that would fall: what the player put there lies there, and the rest is with whoever got it up. */
export function yields(game: Game, e: number): void {
	sheds(game, e);
	addComponent(game.ecs, e, Carries);
	Carries[e] = new Pack({ grids: { pack: { width: 1, height: 1, placed: [] } }, worn: { by_slot: {} } });
}

function goes(game: Game, e: number): Dweller {
	const [foe, who] = [Enemy[e], dweller(e)];
	for (const { gore } of Object.values(game.lies)) gore.forget(foe);
	Body[e].dispose();
	foe.dispose();
	removeEntity(game.ecs, e);
	delete Enemy[e];
	delete Body[e];
	delete Side[e];
	delete In[e];
	delete Struck[e];
	delete Carries[e];
	delete Bulk[e];
	delete Hunts[e];
	return who;
}

/** Where a save has the things of a body lie: out in the valley, on its floor. */
const lain = (e: number) => ({ x: Enemy[e].middle.x, ...(In[e] === 'valley' && { y: Enemy[e].at.y }), z: Enemy[e].middle.z });
/** Whether it is the body of one of the player's own. */
export const falls = (e: number): boolean => Side[e] === 'ally' && !called(e) && !!Enemy[e].fallen;
/** All that is still to be had from a body. */
const borne = (e: number): Some[] => (Carries[e]?.grid.placed ?? []).map(({ item }) => ({ ref: item.item_ref as Ref, count: item.count, ...own(item) }));

/** The bow and arrows that are to be seen on a dead archer but had no room in their bag. */
function lacking(e: number): Some[] {
	const { arrows, bow } = Enemy[e].spoils;
	return Carries[e] ? Carries[e].lacks.filter(({ ref }) => (ref === BOW ? bow : arrows)) : [...(bow ? [{ ref: BOW, count: 1 } as Some] : []), ...(arrows ? [{ ref: ARROW, count: arrows } as Some] : [])];
}
const strings = ({ ref }: Some): boolean => ref === BOW || ref === ARROW;
/** Those of them that are the dead one's own. */
const strung = (e: number): Some[] => [...(Carries[e] ? theirs(Carries[e]).filter(strings) : []), ...lacking(e)];

/** The bow and arrows on a dead archer: of the pile of whoever put them there, or else of that one, if the zone knows them. */
export function quivered({ warren }: Pick<Game, 'warren'>, e: number): ReturnType<typeof off> {
	return off(laid(warren.seed, home(e)), Carries[e]?.pile, [...borne(e).filter(strings), ...lacking(e)]);
}

/** Takes away the dead who have got up, but for the bow and arrows they had. */
export function clears(game: Game): void {
	for (const e of game.claims) shuts(game, e);
	for (const e of game.claims.splice(0)) {
		if (!Enemy[e]) continue;
		const { middle: at } = Enemy[e];
		const own = strung(e);
		const fell = game.drops.spill(at, at.y + 0.3, quivered(game, e));
		if (Side[e] === 'foe') game.host?.spills(home(e), fell, own);
		// Whoever got up has the same things on them.
		if (Carries[e]) {
			for (const ref of [BOW, ARROW]) while (Carries[e].take(ref));
			Carries[e].lacks = [];
		}
		const foe = Side[e] === 'foe';
		const who = goes(game, e);
		if (foe) game.haunts?.leave(who, true);
	}
}

/** Moves those who stand in one another apart, each by half. */
export function apart(standing: Vector3[]): void {
	standing.forEach((a, i) => {
		for (const b of standing.slice(i + 1)) {
			const [x, z] = [b.x - a.x, b.z - a.z];
			const far = Math.hypot(x, z);
			const over = GIRTH * 2 - far;
			if (over <= 0 || Math.abs(a.y - b.y) > 1) continue;
			const [dx, dz] = far > 1e-6 ? [x / far, z / far] : [1, 0];
			a.x -= (dx * over) / 2;
			a.z -= (dz * over) / 2;
			b.x += (dx * over) / 2;
			b.z += (dz * over) / 2;
		}
	});
}

/** How near the player allies let themselves be, in metres, and how fast they step back to it, a share a second. */
const SPACE = 0.9;
const BACKS = 4;

/** Has allies give way to the player: never in them, and soon not right up against them. */
export function giveWay(allies: Vector3[], me: { x: number; y: number; z: number }, dt: number): void {
	for (const a of allies) {
		const [x, z] = [a.x - me.x, a.z - me.z];
		const far = Math.hypot(x, z);
		if (far >= SPACE || Math.abs(a.y - me.y) > 1) continue;
		const [dx, dz] = far > 1e-6 ? [x / far, z / far] : [1, 0];
		const to = Math.max(RADIUS + GIRTH, far + (SPACE - far) * Math.min(1, dt * BACKS));
		[a.x, a.z] = [me.x + dx * to, me.z + dz * to];
	}
}

/** Two who fight beside the player, each with a sword, a step behind them on either hand; or those who were left when the game was saved. */
function gather(game: Game): void {
	const { ground, me, warren } = game;
	const starts = COMPANY.map((id, i): Dweller => ({ id, kind: 'bandit', at: beside(ground, warren.start, me.yaw, i > 0), yaw: me.yaw + Math.PI, gone: 0 }));
	for (const who of game.resumes?.allies ?? starts) {
		const sword = join(game, who);
		if (sword) game.coats.push(sword);
	}
}

/** Puts someone at the player's side, with the sword they have if they have a hand for it. */
export function join(game: Game, who: Dweller): [Coat, Mesh] | null {
	const e = spawn(game, who, 'ally');
	const ref = sworded(game.pack.kept, who.id);
	return !ref || lost(who.gone, 'hand_r') ? null : arm(game, Enemy[e], ref);
}

/** Gives someone a sword. */
export function arm(game: Game, foe: Foe, ref: Ref = STARTS): [Coat, Mesh] {
	const blood = new Coat(128, 128, 2.5e-4);
	const mesh = casts(new Mesh(game.blade.geometry, surface({ map: STEEL(), smooth: true, shine: 1.4, blood, heats: true })));
	foe.hold({ mesh, blood }, game.bearing.held);
	wield(foe, ref);
	return [blood, mesh];
}

export const allied = (game: Game) => bodies(game).filter((e) => Side[e] === 'ally');
/** The same with those who are still on the other side of a doorway. */
export const company = (game: Game) => [...those(game, 'dungeon'), ...those(game, 'valley')].filter((e) => Side[e] === 'ally');

/** The one the player has woken, if it still stands. */
export const thrall = (game: Game): number | null => company(game).find((e) => Home[e] === THRALL && !Enemy[e].fallen) ?? null;

/** Those of the player's company who are dead, by their ids. */
export function lamented(game: Game): string[] {
	const live = new Set(company(game).filter((e) => !Enemy[e].fallen).map((e) => Home[e]));
	return COMPANY.filter((id) => !live.has(id));
}

/** Has those who come back wait for someone at `by` who looks along `yaw`, whole; what was left of them is gone. */
export function raise(game: Game, ids: string[], by: { x: number; z: number; yaw: number }): void {
	const { ground } = game;
	for (const id of ids) {
		for (const e of allied(game)) if (Home[e] === id) remove(game, e);
		const at = new Vector3(id === COMPANY[0] ? -1 : 1, 0, -1.3).applyAxisAngle(new Vector3(0, 1, 0), by.yaw).add(new Vector3(by.x, 0, by.z));
		const wall = ground.struck(new Vector3(by.x, 1, by.z), at.clone().setY(1));
		if (wall) at.copy(wall.at).addScaledVector(wall.normal, GIRTH);
		ground.collide(at, GIRTH, 0);
		join(game, { id, kind: 'bandit', at: { x: at.x, z: at.z }, yaw: by.yaw, gone: 0 });
	}
}

/** Those who live in the dungeon: they are there when the player is near, and as they were left. */
export function enemies(game: Game): System {
	const { feet, ground, me, warren } = game;
	const { camera } = game.stage;
	const { start } = warren;
	const haunts = (game.haunts = new Haunts(warren, game.resumes?.haunts));
	const [view, sphere, seen] = [new Frustum(), new Sphere(new Vector3(), SIZE), new Matrix4()];

	// One down the first road, as far as there is floor for it, and facing whoever comes in.
	const eye = new Vector3(start.x, 1, start.z);
	const way = new Vector3(-Math.sin(me.yaw), 0, -Math.cos(me.yaw));
	const wall = ground.struck(eye, eye.clone().addScaledVector(way, 8.6));
	const first = new Vector3(start.x, 0, start.z).addScaledVector(way, wall ? Math.max(1, wall.at.distanceTo(eye) - 0.6) : 8);
	if (!warren.lair && !game.resumes) {
		const e = spawn(game, { id: 'start', kind: 'bandit', at: { x: first.x, z: first.z }, yaw: me.yaw, gone: 0 });
		game.coats.push([Enemy[e].blood, part(Enemy[e].figure, 'body')]);
	}

	gather(game);
	// Any body will do to have its blood drawn once at the start.
	if (game.resumes) for (const e of bodies(game).slice(0, 1)) game.coats.push([Enemy[e].blood, part(Enemy[e].figure, 'body')]);

	game.keeps.push((save) => {
		// The player may be out of the dungeon, and some may have come after them; those go on from where the player does.
		const live = [...those(game, 'dungeon'), ...those(game, 'valley')].filter((e) => Side[e] === 'foe');
		save.haunts = haunts.keep(live.map((e) => ({ who: { ...dweller(e), ...(In[e] === 'valley' && { at: { ...warren.start } }) }, dead: Enemy[e].fallen !== null })));
		// One still beyond a doorway goes on from where the player does.
		save.allies = company(game).filter((e) => !Enemy[e].fallen && !called(e)).map((e) => ({ ...dweller(e), ...(In[e] !== here(game) && { at: { x: feet.x, z: feet.z } }) }));
		// So are those of the player's own, whose things lie where they fell.
		for (const e of company(game).filter(falls)) {
			const at = lain(e);
			const { drops } = In[e] === 'valley' ? save.outside! : save;
			for (const { count, ...some } of borne(e)) for (let i = 0; i < count; i++) drops.push({ ...some, ...(Carries[e]?.pile && { pile: Carries[e].pile }), at });
		}
		// The dead are gone when the game goes on, but not what could still be had from them.
		for (const e of live) {
			const { fallen, spoils } = Enemy[e];
			if (!fallen) continue;
			const at = lain(e);
			const { drops } = In[e] === 'valley' ? save.outside! : save;
			for (const { count, ...one } of quivered(game, e)) for (let i = 0; i < count; i++) drops.push({ ...one, at });
		}
	});

	/** Allies make way for the player, and those left out of sight catch up. */
	const catches = strays(game);
	const follow = (e: number, dt: number) => {
		const { at, fallen } = Enemy[e];
		const far = Math.hypot(at.x - feet.x, at.z - feet.z);
		if (fallen) {
			if (far > GOES && !game.gore.near(Enemy[e], feet, GOES)) remove(game, e);
		} else if (far >= ROOM) catches(e, dt);
		else if (Math.abs(at.y - feet.y) < 1) {
			const [x, z] = far > 1e-6 ? [(at.x - feet.x) / far, (at.z - feet.z) / far] : [Math.sin(me.yaw), Math.cos(me.yaw)];
			at.x = feet.x + x * ROOM;
			at.z = feet.z + z * ROOM;
		}
	};

	return (dt) => {
		clears(game);
		for (const e of allied(game)) follow(e, dt);
		for (const e of foes(game)) {
			const { at, fallen } = Enemy[e];
			if (Math.hypot(at.x - feet.x, at.z - feet.z) > (In[e] === 'valley' && raids(Home[e]) ? LEAVES : GOES) && !game.gore.near(Enemy[e], feet, GOES)) {
				const who = remove(game, e);
				// The zone keeps where the others were left.
				if (fallen || !game.host) haunts.leave(who, fallen !== null);
			}
		}
		const who = haunts.next(feet, new Set([...those(game, 'dungeon'), ...those(game, 'valley')].filter((e) => Side[e] === 'foe').map((e) => Home[e])), game.host?.known);
		// One a frame: each is a body to copy.
		if (who) dwells(game, who);
		view.setFromProjectionMatrix(seen.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse));
		// Before they move, so that walls have the last word.
		crowd(bulks(game).filter((e) => !(Side[e] === 'ally' && Bulk[e].under)).map((e) => Bulk[e]));
		giveWay(allied(game).filter((e) => !Enemy[e].fallen).map((e) => Enemy[e].at), feet, dt);
		for (const e of bodies(game)) {
			const foe = Enemy[e];
			const enters = game.entrances.get(foe);
			enters?.before(foe);
			if (!game.host?.moves(e)) foe.update(dt, foe.whom([camera.position, ...game.eyes]));
			enters?.after(dt);
			sphere.center.copy(foe.middle);
			foe.figure.visible = view.intersectsSphere(sphere);
		}
	};
}
