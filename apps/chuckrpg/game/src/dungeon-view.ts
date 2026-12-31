// A page of its own for walking the warren without the game: /dungeon.html?seed=7. Not in the build.
import { PerspectiveCamera, Scene, WebGLRenderer } from 'three';
import { CELL, nearest, outlook } from './dungeon';
import { fire } from './fire';
import { moved } from './mouse';
import { LINES, scene as shared, surface } from './psx';
import { stones, page, relief } from './room';
import { Chambers } from './chambers';
import { PROPS } from './props';
import { Warren } from './warren';

const query = new URLSearchParams(location.search);
const seed = Number(query.get('seed') ?? 7);
const canvas = document.querySelector<HTMLCanvasElement>('#game')!;
const hud = document.querySelector<HTMLElement>('#hud')!;
const renderer = new WebGLRenderer({ canvas, antialias: true });
const camera = new PerspectiveCamera(68, 1, 0.05, 40);
camera.rotation.order = 'YXZ';
const fit = () => {
	camera.aspect = innerWidth / innerHeight;
	camera.updateProjectionMatrix();
	renderer.setSize(Math.round(LINES * Math.min(16 / 9, camera.aspect)), LINES, false);
};
addEventListener('resize', fit);
fit();

const warren = new Warren(seed);
const world = new Scene();
const photos = await stones();
const chambers = new Chambers(warren, surface({ map: page(photos), relief: relief(photos) }), fire());
world.add(chambers.group);

const map = document.querySelector<HTMLCanvasElement>('#map')!;
/** Cells the map shows to a side. */
const SHOWN = 49;
map.width = map.height = SHOWN;
const g = map.getContext('2d')!;
const at = { x: Number(query.get('x') ?? warren.start.x), z: Number(query.get('z') ?? warren.start.z) };
let yaw = Number(query.get('yaw') ?? outlook(warren.open, warren.start));
let pitch = 0;
function chart(): void {
	const [cx, cz] = [Math.floor(at.x / CELL) - (SHOWN >> 1), Math.floor(at.z / CELL) - (SHOWN >> 1)];
	const dot = (p: { x: number; z: number }, color: string) => {
		g.fillStyle = color;
		g.fillRect(Math.floor(p.x / CELL) - cx, Math.floor(p.z / CELL) - cz, 1, 1);
	};
	g.fillStyle = '#111';
	g.fillRect(0, 0, SHOWN, SHOWN);
	g.fillStyle = '#887';
	for (let z = 0; z < SHOWN; z++) for (let x = 0; x < SHOWN; x++) if (warren.open(cx + x, cz + z)) g.fillRect(x, z, 1, 1);
	for (const p of warren.props(at, (SHOWN / 2) * CELL)) if (PROPS[p.kind].blows) dot(p, p.kind === 'door' ? '#c44' : p.kind === 'wall' ? '#4cf' : p.kind === 'chest' ? '#fd5' : '#b73');
	dot(at, '#fff');
}
/** Redrawn only on reaching a new cell or breaking something. */
let charted = '';
let broken = 0;

const keys = new Set<string>();
addEventListener('keydown', (e) => keys.add(e.code));
addEventListener('keydown', (e) => {
	const door = e.code === 'KeyE' && warren.ahead(at, yaw, 2.2, 'door');
	if (door) warren.push(door, at);
});
addEventListener('keyup', (e) => keys.delete(e.code));
addEventListener('blur', () => keys.clear());
canvas.addEventListener('click', () => {
	if (document.pointerLockElement !== canvas) return void canvas.requestPointerLock();
	const p = warren.ahead(at, yaw);
	if (!p || !warren.smash(p)) return;
	chambers.drop(p);
	broken++;
	charted = '';
});
addEventListener('pointermove', (e) => {
	if (document.pointerLockElement !== canvas) return;
	const [x, y] = moved(e);
	yaw -= x * 0.0024;
	pitch = Math.min(1.4, Math.max(-1.4, pitch - y * 0.0024));
});

let last = performance.now();
let slowest = 0;
renderer.setClearColor(0x060705);
renderer.setAnimationLoop((now) => {
	const dt = Math.min(0.05, Math.max(0, (now - last) / 1000));
	last = now;
	const ahead = +keys.has('KeyW') - +keys.has('KeyS');
	const side = +keys.has('KeyD') - +keys.has('KeyA');
	const pace = (3.2 * dt) / Math.max(1, Math.hypot(ahead, side));
	at.x += (side * Math.cos(yaw) - ahead * Math.sin(yaw)) * pace;
	at.z += (-side * Math.sin(yaw) - ahead * Math.cos(yaw)) * pace;
	warren.footing.collide(at, 0.3);
	const from = performance.now();
	const before = chambers.size;
	chambers.update(at);
	chambers.swing(dt);
	chambers.turn(dt);
	if (chambers.size > before) slowest = Math.max(slowest, performance.now() - from);
	camera.position.set(at.x, 1.62, at.z);
	camera.rotation.set(pitch, yaw, 0);
	const lit = nearest(warren.torches(at), at, 4);
	for (let i = 0; i < 4; i++) {
		const { torch, bright } = lit[i] ?? { torch: { x: 0, y: 0, z: 0 }, bright: 0 };
		shared.uLamps.value[i].set(torch.x, torch.y, torch.z, 12.5);
		shared.uLampColors.value[i].set(1.6, 1.22, 0.8).multiplyScalar(bright);
	}
	renderer.render(world, camera);
	const here = `${Math.floor(at.x / CELL)},${Math.floor(at.z / CELL)}`;
	if (here !== charted) chart();
	charted = here;
	const { calls, triangles } = renderer.info.render;
	hud.textContent = `seed ${seed}   ${chambers.size} blocks   slowest block ${slowest.toFixed(1)} ms   ${calls} draws   ${triangles} triangles   ${broken} broken\nclick to look, WASD walks, click breaks, E opens doors`;
});

Object.assign(globalThis, { view: { warren, chambers, at } });
