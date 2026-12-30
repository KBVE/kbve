import { useState, type MouseEvent, type PointerEvent } from 'react';
import type { InputSend } from './vibeshineInput';

export interface KbdMods {
	shift: boolean;
	ctrl: boolean;
	alt: boolean;
	meta: boolean;
}

export interface KeyDef {
	code: string;
	key: string;
	shiftKey?: string;
	label?: string;
	wide?: number;
}

export interface KeyMessage {
	type: 'key_down' | 'key_up';
	key: string;
	code: string;
	repeat: false;
	modifiers: { alt: boolean; ctrl: boolean; shift: boolean; meta: boolean };
}

type ModName = keyof KbdMods;

const MOD_KEYS: { name: ModName; code: string; key: string }[] = [
	{ name: 'ctrl', code: 'ControlLeft', key: 'Control' },
	{ name: 'alt', code: 'AltLeft', key: 'Alt' },
	{ name: 'meta', code: 'MetaLeft', key: 'Meta' },
	{ name: 'shift', code: 'ShiftLeft', key: 'Shift' },
];

const NO_MODS: KbdMods = { shift: false, ctrl: false, alt: false, meta: false };

const flags = (m: KbdMods) => ({
	alt: m.alt,
	ctrl: m.ctrl,
	shift: m.shift,
	meta: m.meta,
});

/** One tap as the host should see it: held modifiers down, the key down and up, the modifiers up in reverse, with DOM-accurate flags. */
export function keyMessages(def: KeyDef, mods: KbdMods): KeyMessage[] {
	const out: KeyMessage[] = [];
	const held = MOD_KEYS.filter((m) => mods[m.name]);
	const state: KbdMods = { ...NO_MODS };
	const msg = (
		type: KeyMessage['type'],
		code: string,
		key: string,
	): KeyMessage => ({
		type,
		key,
		code,
		repeat: false,
		modifiers: flags(state),
	});
	for (const m of held) {
		state[m.name] = true;
		out.push(msg('key_down', m.code, m.key));
	}
	const key = mods.shift && def.shiftKey ? def.shiftKey : def.key;
	out.push(msg('key_down', def.code, key));
	out.push(msg('key_up', def.code, key));
	for (const m of [...held].reverse()) {
		state[m.name] = false;
		out.push(msg('key_up', m.code, m.key));
	}
	return out;
}

const letter = (c: string): KeyDef => ({
	code: `Key${c.toUpperCase()}`,
	key: c,
	shiftKey: c.toUpperCase(),
});
const sym = (code: string, key: string, shiftKey: string): KeyDef => ({
	code,
	key,
	shiftKey,
});
const named = (code: string, key: string, label: string, wide = 1): KeyDef => ({
	code,
	key,
	label,
	wide,
});

const DIGIT_SHIFT = ')!@#$%^&*(';
const digit = (n: number): KeyDef => ({
	code: `Digit${n}`,
	key: String(n),
	shiftKey: DIGIT_SHIFT[n],
});

const ESC = named('Escape', 'Escape', 'Esc');
const TAB = named('Tab', 'Tab', 'Tab', 1.5);
const ENTER = named('Enter', 'Enter', 'Enter', 1.75);
const BACKSPACE = named('Backspace', 'Backspace', '⌫', 1.5);
export const SPACE = named('Space', ' ', 'Space', 5);
export const ARROWS = [
	named('ArrowLeft', 'ArrowLeft', '←'),
	named('ArrowUp', 'ArrowUp', '↑'),
	named('ArrowDown', 'ArrowDown', '↓'),
	named('ArrowRight', 'ArrowRight', '→'),
];

export const MAIN_ROWS: KeyDef[][] = [
	[
		ESC,
		...[1, 2, 3, 4, 5, 6, 7, 8, 9, 0].map(digit),
		sym('Minus', '-', '_'),
		sym('Equal', '=', '+'),
		BACKSPACE,
	],
	[
		TAB,
		...'qwertyuiop'.split('').map(letter),
		sym('BracketLeft', '[', '{'),
		sym('BracketRight', ']', '}'),
		sym('Backslash', '\\', '|'),
	],
	[
		...'asdfghjkl'.split('').map(letter),
		sym('Semicolon', ';', ':'),
		sym('Quote', "'", '"'),
		ENTER,
	],
	[
		...'zxcvbnm'.split('').map(letter),
		sym('Comma', ',', '<'),
		sym('Period', '.', '>'),
		sym('Slash', '/', '?'),
		sym('Backquote', '`', '~'),
	],
];

export const FN_ROWS: KeyDef[][] = [
	[ESC, ...[1, 2, 3, 4, 5, 6].map((n) => named(`F${n}`, `F${n}`, `F${n}`))],
	[
		TAB,
		...[7, 8, 9, 10, 11, 12].map((n) => named(`F${n}`, `F${n}`, `F${n}`)),
	],
	[
		named('Insert', 'Insert', 'Ins'),
		named('Home', 'Home', 'Home'),
		named('PageUp', 'PageUp', 'PgUp'),
		named('Delete', 'Delete', 'Del'),
		named('End', 'End', 'End'),
		named('PageDown', 'PageDown', 'PgDn'),
		ENTER,
	],
];

const label = (def: KeyDef, shift: boolean) =>
	def.label ?? (shift && def.shiftKey ? def.shiftKey : def.key);

/** On-screen keyboard for touch devices; taps go to the host as key_down/key_up over `send`. */
export function VibeshineKeyboard({
	send,
	onClose,
}: {
	send: InputSend;
	onClose: () => void;
}) {
	const [mods, setMods] = useState<KbdMods>(NO_MODS);
	const [page, setPage] = useState<'main' | 'fn'>('main');

	const press = (def: KeyDef) => {
		for (const m of keyMessages(def, mods)) {
			send(JSON.stringify({ ...m, ts: performance.now() }));
		}
		if (mods.shift) setMods((m) => ({ ...m, shift: false }));
	};
	const toggle = (name: ModName) =>
		setMods((m) => ({ ...m, [name]: !m[name] }));

	const tap = (fn: () => void) => ({
		onPointerDown: (e: PointerEvent) => {
			e.preventDefault();
			e.stopPropagation();
			fn();
		},
		onContextMenu: (e: MouseEvent) => e.preventDefault(),
	});

	const keyButton = (def: KeyDef, i: number) => (
		<button
			key={`${def.code}-${i}`}
			type="button"
			tabIndex={-1}
			className="vibeshine-kbd__key"
			style={def.wide ? { flexGrow: def.wide } : undefined}
			{...tap(() => press(def))}>
			{label(def, mods.shift)}
		</button>
	);
	const modButton = (name: ModName, text: string) => (
		<button
			type="button"
			tabIndex={-1}
			aria-pressed={mods[name]}
			className={`vibeshine-kbd__key vibeshine-kbd__key--mod${mods[name] ? ' vibeshine-kbd__key--active' : ''}`}
			{...tap(() => toggle(name))}>
			{text}
		</button>
	);

	const rows = page === 'main' ? MAIN_ROWS : FN_ROWS;
	return (
		<div
			className="vibeshine-kbd"
			role="group"
			aria-label="On-screen keyboard"
			onPointerDown={(e) => e.preventDefault()}>
			{rows.map((row, r) => (
				<div className="vibeshine-kbd__row" key={`${page}-${r}`}>
					{row.map(keyButton)}
				</div>
			))}
			<div className="vibeshine-kbd__row">
				{modButton('shift', 'Shift')}
				{modButton('ctrl', 'Ctrl')}
				{modButton('alt', 'Alt')}
				{modButton('meta', 'Win')}
				{keyButton(SPACE, 0)}
				{ARROWS.map(keyButton)}
				<button
					type="button"
					tabIndex={-1}
					className="vibeshine-kbd__key vibeshine-kbd__key--mod"
					{...tap(() =>
						setPage((p) => (p === 'main' ? 'fn' : 'main')),
					)}>
					{page === 'main' ? 'Fn' : 'ABC'}
				</button>
				<button
					type="button"
					tabIndex={-1}
					aria-label="Close keyboard"
					className="vibeshine-kbd__key vibeshine-kbd__key--close"
					{...tap(onClose)}>
					✕
				</button>
			</div>
		</div>
	);
}
