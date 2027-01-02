import { describe, expect, it } from 'vitest';
import { controls, halted, KEY, leaving, outdated, parted, paused, Picker, places, spot } from './screens';
import { KEYS } from './ui';
import { LONGEST, named, type Save } from './save';
import { home as front, ago, erasing, games, changing, fetching, likely, naming, stands, suits, unreached } from './title';
import { joining } from './account';
import { USUAL, preferences } from './settings';
import { paper } from './faces.fixture';

globalThis.document = paper() as Document;

const now = 1e12;
const held = { version: 1, seed: 1, when: now - 7200e3, at: { x: 5, z: 5 }, kept: { grids: {} }, allies: [{}, {}] } as unknown as Save;
const home = games([null, held, { ...held, fresh: true }], now);

describe('the controls', () => {
	it('are listed clear of the way back, on the smallest picture there is', () => {
		const { keys, rows } = places(controls(), 480, 360);
		expect(keys + KEYS().length * KEY).toBeLessThanOrEqual(rows[0].y);
		expect(rows[0].y + rows[0].h).toBeLessThanOrEqual(360);
	});
});

describe('the title', () => {
	it('has a new game in each empty slot, and goes on from the others', () => {
		expect(home.rows.map((r) => [r.does, r.name, r.card?.tells])).toEqual([
			['play 0', 'New character', ['Slot 1 is empty']],
			['play 1', 'Character 2', ['The upper halls', '0 coins, 2 allies', '2 hours ago']],
			['play 2', 'Character 3', ['The valley', 'just begun', '2 hours ago']],
			['back', 'Back', undefined],
		]);
		expect([30e3, 60e3, 3600e3 * 23, 86400e3 * 3].map(ago)).toEqual(['just now', '1 minute ago', '23 hours ago', '3 days ago']);
	});

	it('erases only a slot that has something in it, and only when asked again', () => {
		const p = new Picker(home);
		expect(p.key('Enter')).toBe('play 0');
		p.key('ArrowRight');
		expect(p.key('Enter')).toBe('play 1');
		expect(p.side).toBe(false);
		expect([p.key('ArrowDown'), p.key('Enter')]).toEqual([null, 'change 1']);
		p.show(erasing(1, held, now));
		expect(p.key('Enter')).toBe('cards');
	});

	it('goes from card to card, and down to the way back and up again to the same one', () => {
		const p = new Picker(home);
		const goes = (code: string) => [p.key(code), p.on, p.side];
		expect(goes('ArrowLeft')).toEqual([null, 2, false]);
		expect(goes('ArrowRight')).toEqual([null, 0, false]);
		// An empty one has nothing at its foot.
		expect(goes('ArrowDown')).toEqual([null, 3, false]);
		expect(goes('ArrowUp')).toEqual([null, 0, false]);
		p.key('KeyD');
		expect(goes('KeyS')).toEqual([null, 1, true]);
		expect(goes('KeyS')).toEqual([null, 3, false]);
		expect(goes('KeyW')).toEqual([null, 1, false]);
		expect(goes('KeyW')).toEqual([null, 3, false]);
	});

	it('calls each by its name, or by its slot', () => {
		const called = { ...held, name: ' Zoë\n the  Bold ' };
		expect(games([called, held], now).rows.map((r) => r.name)).toEqual(['Zoë the Bold', 'Character 2', 'Back']);
		expect([changing(0, called).heading, erasing(0, called, now).heading, erasing(1, held, now).heading]).toEqual(['Zoë the Bold', 'Erase Zoë the Bold?', 'Erase Character 2?']);
		expect(['', '  ', '\u0000', 5, undefined, 'x'.repeat(40)].map(named)).toEqual([undefined, undefined, undefined, undefined, undefined, 'x'.repeat(LONGEST)]);
	});

	it('names a new one before it is begun, and one there is without beginning it', () => {
		expect(naming(2, 'Zo', true).rows.map((r) => [r.does, r.value])).toEqual([['typed', 'Zo_'], ['begin 2', undefined], ['cards', undefined]]);
		expect(naming(2, 'Zo', false).rows.map((r) => r.does)).toEqual(['typed', 'called 2', 'change 2']);
	});

	it('shows what each wears', () => {
		const clad = { ...held, kept: { grids: {}, worn: { by_slot: { head: { item_ref: 'iron-sword' } } } } } as unknown as Save;
		expect(games([clad, null], now).rows.map((r) => r.card?.worn)).toEqual([{ head: 'iron-sword' }, {}, undefined]);
	});

	it('has the game that was last played made meanwhile, or a new one if there is none', () => {
		const later = { ...held, when: now };
		expect(likely([null, held, later])).toEqual({ slot: 2, save: later });
		expect(likely([null, held, later], 1)).toEqual({ slot: 1, save: held });
		expect(likely([null, held, later], 0)).toEqual({ slot: 0, save: null });
		expect(likely([null, null, null])).toEqual({ slot: null, save: null });
		expect(likely([null, held, null], 9)).toEqual({ slot: 1, save: held });
	});

	it('begins at once only what was made', () => {
		const one = likely([null, held, null]);
		expect([suits(one, 1, held), suits(one, 1, null), suits(one, 0, null), suits(one, 1, { ...held, when: now })]).toEqual([true, false, false, false]);
		const none = likely([null, null, null]);
		expect([suits(none, 0, null), suits(none, 2, null), suits(none, 1, held)]).toEqual([true, true, false]);
	});
});

describe('the first screen', () => {
	it('signs out from the pause too', () => {
		expect(paused('Zoë').rows.map((r) => r.does)).toEqual(['resume', 'settings', 'part', 'leave']);
		expect(paused('Zoë').note).toBe('Signed in as Zoë');
		expect(paused(null).rows.map((r) => r.does)).toEqual(['resume', 'settings', 'leave']);
	});

	it('says where the game was last saved, once it was', () => {
		const of = { here: null as number | null, there: null as number | null, line: null as boolean | null, ended: false, stale: false };
		expect(stands(of, now)).toBeUndefined();
		expect(stands({ ...of, here: now }, now)).toBe('Saved in this browser just now');
		expect(stands({ ...of, here: now, there: now - 120e3 }, now)).toBe('Saved in this browser just now');
		expect(stands({ ...of, here: now - 60e3, there: now - 60e3 }, now)).toBe('Saved to your account 1 minute ago');
		expect(stands({ ...of, here: now, ended: true }, now)).toBe('Not saved here: you play on another page');
		const both = { ...of, here: now, there: now, line: true };
		expect(stands(both, now, false), 'the zone has yet to write what was done').toBe('Saved in this browser just now');
		expect(stands(both, now, true)).toBe('Saved to your account just now');
		expect(stands({ ...both, line: false }, now)).toBe('No line to the server: what you do is kept here until it is back');
		expect(stands({ ...both, line: false, stale: true }, now)).toBe('ChuckRPG has been updated');
		expect([paused('Zoë', 'x').note, paused(null, 'x').note]).toEqual(['Signed in as Zoë  ·  x', 'x']);
	});

	it('of a game that may not go on here has no way back into it', () => {
		expect(halted('elsewhere').rows.map((r) => r.does)).toEqual(['here', 'quit']);
		expect(halted('both').rows.map((r) => r.does)).toEqual(['mine', 'theirs', 'quit']);
		expect(halted('out').rows.map((r) => r.does)).toEqual(['quit']);
		expect([new Picker(halted('elsewhere')).key('Escape'), new Picker(halted('out')).key('Escape')]).toEqual([null, null]);
	});

	it('of a game that waits for the zone leads to the title and nowhere else, and says so once it takes long', () => {
		const all = (['joins', 'rejoins', 'long', 'full'] as const).map((why) => parted(why));
		for (const screen of all) expect([screen.rows.map((r) => r.does), new Picker(screen).key('Escape')]).toEqual([['leave'], null]);
		expect(all.map((s) => s.heading)).toEqual(['Connecting…', 'Connecting again…', 'The server cannot be reached', 'The valley is full']);
		expect(all[2].note).toMatch(/^Nothing is lost/);
		expect(parted('old')).toEqual(outdated());
	});

	it('of a page of another release can load it again, and is not played on', () => {
		expect(outdated().rows.map((r) => r.does)).toEqual(['again', 'leave']);
		expect(new Picker(outdated()).key('Escape')).toBeNull();
		const does = (stale: boolean) => paused(null, undefined, stale).rows.map((r) => r.does);
		expect([does(false), does(true)]).toEqual([['resume', 'settings', 'leave'], ['resume', 'again', 'settings', 'leave']]);
	});

	it('signs out from where it says who is signed in', () => {
		const shown = (s: ReturnType<typeof front>) => [s.note, ...s.rows.map((r) => `${r.does} ${r.name}`)];
		expect(shown(front({ name: 'Zoë' }))).toEqual(['Signed in as Zoë', 'games Play', 'settings Settings', 'part Sign out']);
		expect(shown(front({ name: null }))).toEqual(['Sign in to play online', 'account Sign in / Guest', 'settings Settings']);
		expect(shown(front({ name: undefined }))[1]).toBe('account Sign in / Guest');
		expect(shown(front())).toEqual([undefined, 'games Play', 'settings Settings']);
	});
});

describe('a screen', () => {
	it('fits in the smallest picture there is, with no line over another', () => {
		for (const screen of [front(), front({ name: null }), front({ name: 'Zoë' }), home, { ...home, note: 'x' }, joining(), changing(1, held), naming(0, 'M'.repeat(16), true), fetching(), unreached(), preferences(USUAL), controls(), paused(), paused('Zoë'), halted('elsewhere'), halted('both'), halted('out'), parted('joins'), parted('long'), parted('full'), outdated(), leaving(), erasing(1, held, now)])
			for (const [w, h] of [[640, 360], [480, 360], [960, 540]]) {
				const { heading, rows } = places(screen, w, h);
				expect(heading).toBeGreaterThan(20);
				rows.forEach((r, i) => {
					expect(r.y).toBeGreaterThan(heading + (i ? 0 : 22));
					expect(r.x).toBeGreaterThanOrEqual(0);
					expect(r.x + r.w).toBeLessThanOrEqual(w);
					const last = rows[i - 1];
					if (i) expect(r.y >= last.y + last.h || r.x >= last.x + last.w).toBe(true);
					expect(r.y + r.h).toBeLessThanOrEqual(h);
				});
			}
	});

	it('is chosen from by keys, by numbers and by the pointer alike', () => {
		const p = new Picker(paused());
		expect(p.key('Enter')).toBe('resume');
		p.key('KeyW');
		expect(p.key('Space')).toBe('leave');
		expect(p.key('Digit2')).toBe('settings');
		expect(p.key('Digit9')).toBeNull();
		p.show(home);
		const [w, h] = [640, 360];
		places(home, w, h).rows.forEach((r, i) => {
			expect(p.click(r.x + 5, r.y + 5, w, h)).toBe(home.rows[i].does);
			if (r.side) expect(p.click(r.side.x + 5, r.side.y + 5, w, h)).toBe(home.rows[i].side!.does);
		});
		expect(p.click(2, 2, w, h)).toBeNull();
		p.show(controls());
		expect(p.key('Escape')).toBe('settings');
	});
});

it('the pointer is on the line it is seen over, whatever the size of the window', () => {
	// As the stage is fitted: so many dots, each shown as `scale` of the screen's own, of which there are `dense` to a pixel of the page.
	for (const [width, height, scale, dense] of [[640, 360, 3, 1], [864, 559, 4, 2], [853, 480, 4, 1.5], [480, 360, 1, 1]]) {
		const shown = scale / dense;
		const stage = { width, height, getBoundingClientRect: () => ({ left: 0, top: 0, width: width * shown, height: height * shown }) as DOMRect };
		for (const screen of [paused(), leaving(), home, preferences()]) {
			const p = new Picker(screen);
			places(screen, width, height).rows.forEach((r, i) => {
				for (const [x, y] of [[r.x + 1, r.y + 1], [r.x + 1, r.y + r.h - 1], [r.x + r.w / 2, r.y + r.h / 2]]) {
					expect(p.point(...spot({ clientX: x * shown, clientY: y * shown }, stage))).toBe(true);
					expect(p.on).toBe(i);
				}
				expect(p.point(...spot({ clientX: (r.x - 2) * shown, clientY: (r.y + 2) * shown }, stage))).toBe(false);
			});
		}
	}
});
