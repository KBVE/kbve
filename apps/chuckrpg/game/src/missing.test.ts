import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const AT = 'https://chuckrpg.com/play/';
let win: EventTarget;
let answers: () => Promise<{ status: number }>;
beforeEach(() => {
	vi.resetModules();
	win = new EventTarget();
	vi.stubGlobal('location', { href: AT });
	vi.stubGlobal('addEventListener', win.addEventListener.bind(win));
	vi.stubGlobal('fetch', vi.fn(() => answers()));
});
afterEach(() => vi.unstubAllGlobals());
const settled = () => new Promise((go) => setTimeout(go));

async function told() {
	const { DefaultLoadingManager: manager } = await import('three');
	const { missed, whenMissing } = await import('./missing');
	const heard = vi.fn();
	return { manager, missed, whenMissing, heard };
}

it('tells once of a model that is gone', async () => {
	answers = async () => ({ status: 404 });
	const { manager, whenMissing, heard } = await told();
	whenMissing(heard);
	manager.itemError('./models/houses/inn.glb');
	manager.itemError('./models/wolf.glb');
	await settled();
	expect(heard).toHaveBeenCalledTimes(1);
});

it('says nothing of a line that dropped, a server that is down or a picture within a model', async () => {
	const { manager, whenMissing, heard } = await told();
	whenMissing(heard);
	answers = () => Promise.reject(new TypeError('Failed to fetch'));
	manager.itemError('./models/wolf.glb');
	await settled();
	answers = async () => ({ status: 503 });
	manager.itemError('./models/wolf.glb');
	await settled();
	answers = async () => ({ status: 404 });
	manager.itemError('blob:https://chuckrpg.com/1');
	await settled();
	expect(heard).not.toHaveBeenCalled();
});

it('tells of what was gone before anyone asked, and of a part of the code', async () => {
	answers = async () => ({ status: 404 });
	const early = await told();
	await early.missed('./textures/bark.png');
	early.whenMissing(early.heard);
	expect(early.heard).toHaveBeenCalledTimes(1);

	vi.resetModules();
	const { whenMissing, heard } = await told();
	whenMissing(heard);
	win.dispatchEvent(Object.assign(new Event('vite:preloadError'), { payload: new Error(`Failed to fetch dynamically imported module: ${AT}assets/inn-D6SFUHav.js`) }));
	await settled();
	expect(heard).toHaveBeenCalledTimes(1);
	expect(fetch).toHaveBeenLastCalledWith(`${AT}assets/inn-D6SFUHav.js`, expect.anything());
});
