import { breath } from './breath';
import { load } from './figures';
import { file } from './files';
import { Carries, Enemy, create, foes, warm, type System } from './game';
import { Hud } from './hud';
import { lush } from './lush';
import { scene as shared } from './psx';
import { stones } from './room';
import { below, keep, owned, read, SHARED, write, type Save } from './save';
import { asks, autosave, begins, held, kept, lost, owing, pends, sends } from './roster';
import { Stage } from './stage';
import { whenMissing } from './missing';
import { strays } from './strays';
import { tally } from './tally';
import { Title } from './title';
import { tour } from './tour';
import { joins, online } from './online/online';
import { about } from './online/track';
import { chat } from './talk';
import { afterlife } from './systems/afterlife';
import { allies } from './systems/allies';
import { attack } from './systems/attack';
import { archery } from './systems/bow';
import { beasts } from './systems/beasts';
import { brands } from './systems/brands';
import { burns } from './systems/burns';
import { carry } from './systems/carry';
import { charts } from './systems/chart';
import { clerk } from './systems/clerk';
import { combat } from './systems/combat';
import { doors } from './systems/doors';
import { dungeon } from './systems/dungeon';
import { embers } from './systems/embers';
import { fixtures } from './systems/fixtures';
import { enemies } from './systems/foes';
import { guarding } from './systems/guard';
import { health } from './systems/health';
import { heaps } from './systems/heaps';
import { rivals } from './systems/rival';
import { hud as told } from './systems/hud';
import { doorways } from './systems/doorways';
import { villagers } from './systems/folk';
import { input } from './systems/input';
import { torches } from './systems/lights';
import { kicks } from './systems/kick';
import { falling } from './systems/falling';
import { farming } from './systems/farming';
import { foraging } from './systems/foraging';
import { fishing } from './systems/fishing';
import { screes } from './scree';
import { hamlet } from './hamlet';
import { indoors } from './valley';
import { all as within, things, told as thing } from './systems/things';
import { candles } from './systems/candles';
import { cobwebs } from './systems/cobwebs';
import { forage } from './systems/forage';
import { forge } from './systems/forge';
import { mining } from './systems/mining';
import { swapping } from './systems/swap';
import { horses } from './systems/horses';
import { birds } from './systems/birds';
import { insects } from './systems/insects';
import { kites } from './systems/kites';
import { bats } from './systems/bats';
import { butterflies } from './systems/butterflies';
import { fowls } from './systems/fowls';
import { spiders } from './systems/spiders';
import { lift } from './systems/lift';
import { limbs } from './systems/limbs';
import { loot } from './systems/loot';
import { mark } from './systems/mark';
import { player } from './systems/player';
import { shields } from './systems/shield';
import { rolling } from './systems/roll';
import { shrine } from './systems/shrine';
import { stairs } from './systems/stairs';
import { sorcery } from './systems/sorcery';
import { spell } from './systems/spell';
import { raids } from './systems/raids';
import { learns } from './horse';
import { turns } from './search';
import { surface } from './systems/surface';
import { hilt } from './systems/sword';
import { lectern } from './systems/lectern';
import { stones as gravel } from './systems/stones';
import { rages } from './systems/rage';
import { tipping } from './systems/tips';
import { repairs } from './systems/repairs';
import { bounties } from './systems/bounties';
import { locks, pockets } from './systems/thieving';
import { smithy } from './systems/smithy';
import { boons } from './systems/boons';
import { kitchen } from './systems/kitchen';
import { physick } from './systems/physick';
import { carpentry } from './systems/carpentry';
import { jeweller } from './systems/jeweller';
import { leather } from './systems/leather';
import { mendery } from './systems/mendery';
import { apiary } from './systems/apiary';
import { cipher } from './systems/cipher';
import { clamp } from './systems/clamp';
import { hustle } from './systems/hustle';
import { echo } from './systems/echo';
import { proving } from './systems/proving';
import { pump } from './systems/pump';
import { rooting } from './systems/rooting';
import { still } from './systems/still';
import { panning } from './systems/panning';
import { training } from './systems/training';
import { tags } from './systems/tags';
import { tallies } from './systems/tallies';
import { brand } from './systems/torch';
import { tarn } from './systems/tarn';
import { wards } from './systems/wards';
import { water } from './systems/water';
import { wolves } from './systems/wolves';
import { woodcutting } from './systems/woodcutting';
import { wind } from './systems/wind';
import { hollows, outcrops } from './systems/ores';
import { printing } from './systems/prints';
import { dress } from './menu';
import { kit } from './belongings';
import { PURSE } from './shop';
import { language, learn, words } from './words';
import { fetchLetters } from './letters';
import { stays } from './resting';
import { quicken } from './swift';
import { ashore } from './wakes';

quicken();
const stage = new Stage(document.querySelector<HTMLCanvasElement>('#game')!);
const hud = new Hud(document.querySelector<HTMLElement>('#hud')!, stage);
const boss = new URLSearchParams(location.search).has('boss');
await fetchLetters(language());
const title = boss ? null : new Title(stage.canvas);
const { save: had } = title?.going ?? { save: null };
const made = had ? { played: had.played, told: had.told, when: had.when } : undefined;
/** How long the title waits for the zone, in milliseconds. After that the game stands still for it. */
const SEAT = 5000;
const anew = () => Math.floor(Math.random() * 2 ** 32);
/** All who play online are in one dungeon. */
const common = !boss && joins();
const save = had && !had.fresh ? below(had, common, anew) : null;
if (save?.outside?.at) save.outside.at = ashore(save.outside.at, common);
const seed = save?.seed ?? (common ? SHARED : had && had.seed !== SHARED ? had.seed : anew());
whenMissing(() => {
	kept.lacks = true;
	kept.changed();
});
const [figures, photos] = await Promise.all([load(file('models/character.glb'), file('models/fights.glb'), file('models/skeleton.glb'), file('models/triceratops.glb'), file('models/keeper.glb'), file('models/armour.glb'), file('models/hair.glb'), file('models/rolls.glb')), stones(), learn()]);
document.documentElement.lang = language();
title?.at(0.3);
/** `?boss` starts at the door of a hall that is guarded. */
const game = await create(stage, figures, photos, seed, boss, save);
if (common && seed === SHARED) game.hours = about();
// Offline, a new game starts with coin to spend at the outfitter's.
if (!save) game.pack.add('coin', PURSE);
if (!save || !owned()) kit(game.pack);
dress(game);
title?.at(0.6);

const magic = spell(game);
const wields = sorcery(game, magic);
const hold = carry(game);
const souls = afterlife(game);
const lights = torches(game);
const air = wind(game);
await breath();
const above = surface(game, lights);
above.scene.add(...screes(game.stuff));
const others = online(game, above.scene);
const village = hamlet(game.stuff.uniforms.map.value, game.stage.renderer);
const inside = things(game, village.rooms, common);
above.scene.add(stays(village.all));
await breath();
const chart = charts(game);
const [leaves, boots, rolls] = [doors(game), kicks(game), rolling(game)];
const swaps = swapping(game);
const [guards, fight, spoils, walks, torch, arm, sword, bow, veil, tell] = [guarding(game), combat(game), loot(game), player(game), brand(game), shields(game), hilt(game), archery(game), health(game), told(game, magic.draw)];
const counts = tallies(game);
const [lasts, angers, tipped] = [boons(game), rages(game), tipping(game)];
/** What of the player's own goes on or wears off. */
const wears: System = (dt, now) => {
	for (const run of [lasts, angers, tipped]) run(dt, now);
};
const [flying, party] = [kites(game, above.scene), allies(game)];
/** What is worked with the hands wherever the player is. */
const rough = gravel(game, stage.world, above.scene);
/** What grows does so wherever the player is. */
const [plot, wild] = [farming(game, above.scene), foraging(game, above.scene, above.bed)];
const picking = forage(game, above.bed, above.bare);
/** In the order they run: each sees what those above it did this frame. */
const hunting = bounties(game, above.scene);
const systems: System[] = [air, plot.tick, wild.tick, flying, stairs(game), guards, leaves, fixtures(game), lift(game), clerk(game), repairs(game), boots, hold.reach, rolls, walks, hold.follow, swaps, torch, others.burn, arm, sword, dungeon(game), attack(game), party, heaps(game), rivals(game), enemies(game), tags(game), picking, water(game), brands(game), burns(game), embers(game), beasts(game), limbs(game), mining(game, stage.world, hollows(game, stage.world)), rough, fight, bats(game), spiders(game), bow, spoils, shrine(game), wears, locks(game), wards(game), hunting, veil, souls.run, above.within, magic, lights, wields, mark(game), chart.run, tell, counts];
/** The same in the soul realm, where the dungeon and all who are in it stand still. */
const beyond: System[] = [air, walks, hold.follow, swaps, torch, arm, sword, bow, wears, veil, souls.run, tell, counts];
turns.idle = learns(game.feet);
/** The same out in the valley. */
const outside: System[] = [air, () => village.near(game.feet.x, game.feet.z), doorways(game, above.scene, village.up), falling(game, above.scene), () => turns.frame(), horses(game, above.scene), villagers(game, above.scene), wolves(game, above.scene), raids(game, above.scene), guards, leaves, boots, rolls, walks, hold.follow, swaps, torch, others.burn, candles(game, above.scene, village.up), arm, sword, fight, bow, wears, veil, spoils, plot.run, wild.run, insects(game, above.scene, above.bed), birds(game, above.scene, village.nests), fowls(game, above.scene), butterflies(game, above.scene, above.bed), cobwebs(game, above.scene), picking, flying, tarn(game, above.scene), inside, smithy(game, above.scene), forge(game, above.scene, village.up), lectern(game, above.scene, village.up), rough, kitchen(game, above.scene), physick(game, above.scene), pockets(game), hunting, leather(game, above.scene), carpentry(game, above.scene), mendery(game, above.scene), jeweller(game, above.scene), training(game, above.scene), mining(game, above.scene, outcrops(game, above.scene, above.rock)), woodcutting(game, above.scene, above.forest), fishing(game, above.scene), panning(game, above.scene), apiary(game, above.scene), cipher(game, above.scene), still(game, above.scene), clamp(game, above.scene), hustle(game, above.scene), pump(game, above.scene), echo(game, above.scene), rooting(game, above.scene), proving(game, above.scene), attack(game, 'valley'), burns(game), party, printing(game), above.without, magic, wields, chart.run, tell, counts];
title?.at(0.7);
await warm(game, [souls.place, above.place]);
title?.at(0.85);

function frame(dt: number, now: number): void {
	shared.uNow.value = now;
	above.pass(dt);
	village.comes();
	if (!game.outside) souls.pass(dt);
	const all = game.outside ? outside : game.realm.in ? beyond : systems;
	for (const run of all) run(dt, now);
	if (chart.draw()) return;
	if (all === outside) above.shades();
	stage.draw(game.lit);
}

const look = () => frame(0, performance.now() / 1000);
/** What a new game leaves in its slot as it begins, before anyone has prayed. */
let first: Save | null = null;
// A save goes on from its altar, which may be in the valley. The dungeon has had one frame by then, which puts away what was only out to be compiled.
if (save ? save.outside?.at : !boss) {
	// Without the houses' floors nobody could be put on one.
	if (save) await village.stood(save.outside!.at!);
	look();
	if (!had) first = { ...keep(game), fresh: true };
	above.begin(save?.outside?.at);
}
// The land comes in pieces, and the houses about the player after it, and all are there before anyone looks; should that fail the game begins without them.
for (const from = performance.now(); title && !(above.whole() && village.whole()) && performance.now() - from < 15000; await breath()) look();
if (title) for (let i = 0; i < 3; i++, await breath()) look();

title?.at(1);
title?.ready();
let [waits, drawn, began] = [0, 0, -1];
const lean = { x: 0, y: 0 };
/** The valley behind the title, at half the pace of most screens, as nobody plays. */
function idle(at: number): void {
	waits = requestAnimationFrame(idle);
	if (at - drawn < 30) return;
	const dt = Math.min(0.1, (at - drawn) / 1000);
	if (began < 0) began = at;
	air(dt, at / 1000);
	drawn = at;
	shared.uNow.value = at / 1000;
	const view = tour((at - began) / 1000);
	const ease = 1 - Math.exp(-dt * 1.5);
	lean.x += (title!.lean.x - lean.x) * ease;
	lean.y += (title!.lean.y - lean.y) * ease;
	village.comes();
	above.vista(at / 1000, view, lean);
	stage.canvas.style.opacity = String(1 - view.dark);
	title!.lives();
}
if (title && above.whole()) waits = requestAnimationFrame(idle);
game.slot = (await title?.chosen) ?? null;
cancelAnimationFrame(waits);
stage.canvas.style.opacity = '';
lost.tell = () => void game.pack.news.push(words('news.only_here'));
game.called = game.slot === null ? undefined : first ? title?.called : read(game.slot)?.name;
if (first && write({ ...first, ...(game.called && { name: game.called }), when: Date.now() }, game.slot)) sends(game.slot!, true);
// It is counted before it is thrown down.
game.pack.thrown.push(...(save?.over ?? []));
tally.strays = () => strays(game, [...Carries, ...game.hauled]);
if (held(game)) {
	tally.opens(game, first ? [] : owing(game.slot!), save?.drawn, save ?? {});
	tally.due.begins(save?.leaves);
}
const saving = autosave(game, made);
kept.again = () => {
	history.replaceState({ slot: game.slot }, '');
	location.reload();
};
if (title && common && held(game))
	for (let [from, at] = [performance.now(), performance.now()]; !begins() && (asks() || performance.now() - from < SEAT); await breath()) {
		const now = performance.now();
		others.pass(Math.min(0.05, (now - at) / 1000));
		at = now;
	}
input(game, saving);
// Only one who is signed in can, and the title is where one signs in.
if (title) chat.start();
if (title) look();
title?.close();
game.awake = !boss;
// What was told of while the seat was waited for.
kept.changed();
let last = performance.now();
stage.renderer.setAnimationLoop((now) => {
	const dt = Math.min(0.05, Math.max(0, (now - last) / 1000));
	last = now;
	const from = performance.now();
	if (!kept.halted) others.pass(dt);
	// All stands still while the pack, the map or the book is open.
	frame(game.menu === null && game.map === null && game.book === null && !kept.halted && !pends() ? dt : 0, now / 1000);
	if (!kept.halted) {
		// What this frame did is told before the next can take them elsewhere.
		tally.tick(dt);
		others.tell();
		if (!pends()) saving.tick();
	}
	hud.count(now, performance.now() - from);
});

// What a check drives the game by; not in the build.
// G goes back and forth between blades and the older tufts.
if (import.meta.env.DEV) addEventListener('keydown', ({ code }) => void (code === 'KeyG' && (lush.value = 1 - lush.value)));
if (import.meta.env.DEV) Object.assign(globalThis, { psx: { ...game, ...stage, draw: magic.draw, foe: Enemy[foes(game)[0]], foes: () => foes(game).map((e) => Enemy[e]), frame, game, seed, bed: above.bed, valley: above.scene, looked: () => (game.thing === null ? null : thing(game.thing)), things: () => within(game), rooms: village.rooms, indoors } });
