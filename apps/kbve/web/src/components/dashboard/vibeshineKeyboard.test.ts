import { describe, expect, it } from 'vitest';
import {
	ARROWS,
	FN_ROWS,
	MAIN_ROWS,
	SPACE,
	keyMessages,
	type KbdMods,
} from './vibeshineKeyboard';

const none: KbdMods = { shift: false, ctrl: false, alt: false, meta: false };
const find = (code: string) => {
	const def = [...MAIN_ROWS, ...FN_ROWS, ARROWS, [SPACE]]
		.flat()
		.find((k) => k.code === code);
	if (!def) throw new Error(code);
	return def;
};
const brief = (mods: KbdMods, code: string) =>
	keyMessages(find(code), mods).map((m) => [m.type, m.code, m.key]);

describe('vibeshine keyboard', () => {
	it('a letter is one down and one up with no modifiers', () => {
		const msgs = keyMessages(find('KeyA'), none);
		expect(msgs).toEqual([
			{
				type: 'key_down',
				key: 'a',
				code: 'KeyA',
				repeat: false,
				modifiers: {
					alt: false,
					ctrl: false,
					shift: false,
					meta: false,
				},
			},
			{
				type: 'key_up',
				key: 'a',
				code: 'KeyA',
				repeat: false,
				modifiers: {
					alt: false,
					ctrl: false,
					shift: false,
					meta: false,
				},
			},
		]);
	});

	it('shift wraps the key and changes its key value', () => {
		const shift = { ...none, shift: true };
		expect(brief(shift, 'KeyA')).toEqual([
			['key_down', 'ShiftLeft', 'Shift'],
			['key_down', 'KeyA', 'A'],
			['key_up', 'KeyA', 'A'],
			['key_up', 'ShiftLeft', 'Shift'],
		]);
		expect(brief(shift, 'Digit1')[1]).toEqual(['key_down', 'Digit1', '!']);
		const msgs = keyMessages(find('KeyA'), shift);
		expect(msgs[1].modifiers.shift).toBe(true);
		expect(msgs[3].modifiers.shift).toBe(false);
	});

	it('ctrl+c holds ctrl around c, flags set on the chord', () => {
		const msgs = keyMessages(find('KeyC'), { ...none, ctrl: true });
		expect(msgs.map((m) => [m.type, m.code, m.key])).toEqual([
			['key_down', 'ControlLeft', 'Control'],
			['key_down', 'KeyC', 'c'],
			['key_up', 'KeyC', 'c'],
			['key_up', 'ControlLeft', 'Control'],
		]);
		expect(msgs[0].modifiers.ctrl).toBe(true);
		expect(msgs[1].modifiers.ctrl).toBe(true);
		expect(msgs[2].modifiers.ctrl).toBe(true);
		expect(msgs[3].modifiers.ctrl).toBe(false);
	});

	it('several modifiers release in reverse order', () => {
		expect(
			brief({ shift: true, ctrl: true, alt: true, meta: false }, 'Tab'),
		).toEqual([
			['key_down', 'ControlLeft', 'Control'],
			['key_down', 'AltLeft', 'Alt'],
			['key_down', 'ShiftLeft', 'Shift'],
			['key_down', 'Tab', 'Tab'],
			['key_up', 'Tab', 'Tab'],
			['key_up', 'ShiftLeft', 'Shift'],
			['key_up', 'AltLeft', 'Alt'],
			['key_up', 'ControlLeft', 'Control'],
		]);
	});

	it('F-keys F1 to F12 carry their own code and key', () => {
		for (let n = 1; n <= 12; n++) {
			expect(brief(none, `F${n}`)).toEqual([
				['key_down', `F${n}`, `F${n}`],
				['key_up', `F${n}`, `F${n}`],
			]);
		}
		expect(brief({ ...none, alt: true }, 'F4')[1]).toEqual([
			'key_down',
			'F4',
			'F4',
		]);
	});

	it('arrows, enter, space and backspace map to their DOM codes', () => {
		expect(brief(none, 'ArrowUp')[0]).toEqual([
			'key_down',
			'ArrowUp',
			'ArrowUp',
		]);
		expect(brief(none, 'ArrowLeft')[0]).toEqual([
			'key_down',
			'ArrowLeft',
			'ArrowLeft',
		]);
		expect(brief(none, 'Enter')[0]).toEqual(['key_down', 'Enter', 'Enter']);
		expect(brief(none, 'Backspace')[0]).toEqual([
			'key_down',
			'Backspace',
			'Backspace',
		]);
		expect(brief({ ...none, shift: true }, 'ArrowUp')[1]).toEqual([
			'key_down',
			'ArrowUp',
			'ArrowUp',
		]);
	});
});
