import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, test } from 'vitest';
import { rustConst } from './e2e/helpers/rust';

const root = resolve(dirname(fileURLToPath(import.meta.url)), '../../../..');

const tree = (files: Record<string, string>): string => {
	const at = mkdtempSync(join(os.tmpdir(), 'rust-const-'));
	for (const [path, body] of Object.entries(files)) {
		mkdirSync(dirname(join(at, path)), { recursive: true });
		writeFileSync(join(at, path), body);
	}
	return at;
};

describe('a rust constant', () => {
	test('is the walk the netplay suite steps by, through its re-export', () => {
		const sheet = readFileSync(join(root, 'crates/rareicon_world/src/sheet.rs'), 'utf-8');
		const walk = Number(sheet.match(/pub const WALK_SPEED: f32 = ([\d.]+);/)?.[1]);
		expect(walk).toBeGreaterThan(0);
		expect(rustConst(root, 'crates/mmorpg_net/src/dim2.rs', 'WALK_SPEED')).toBe(walk);
	});

	test('is the tick rate both ends are written against', () => {
		expect(rustConst(root, 'crates/mmorpg_net/src/lib.rs', 'TICK_HZ')).toBeGreaterThan(0);
	});

	test('follows a single and a braced re-export across crates', () => {
		const at = tree({
			'crates/a/src/lib.rs': 'pub use b::sheet::SPEED;\npub use b::sheet::{OTHER, PACE};\n',
			'crates/b/src/sheet/mod.rs':
				'pub use crate::inner::{PACE, SPEED};\npub const OTHER: u16 = 1_000;\n',
			'crates/b/src/inner.rs': 'pub const SPEED: f32 = 42.5;\npub const PACE: f32 = 7.0;\n',
		});
		expect(rustConst(at, 'crates/a/src/lib.rs', 'SPEED')).toBe(42.5);
		expect(rustConst(at, 'crates/a/src/lib.rs', 'PACE')).toBe(7);
		expect(rustConst(at, 'crates/a/src/lib.rs', 'OTHER')).toBe(1000);
	});

	test('is an error when it is an expression rather than a literal', () => {
		for (const value of ['14.0 * SCALE as f32', '42.0 * 1.15', 'BASE']) {
			const at = tree({ 'crates/a/src/lib.rs': `pub const WALK_SPEED: f32 = ${value};\n` });
			expect(() => rustConst(at, 'crates/a/src/lib.rs', 'WALK_SPEED')).toThrow(/is not a literal/);
		}
	});

	test('reads a suffixed literal and skips a commented-out one', () => {
		const at = tree({
			'crates/a/src/lib.rs':
				'// pub const WALK_SPEED: f32 = 60.0;\n// pub use b::OLD;\npub const WALK_SPEED: f32 = 42.0_f32;\n',
		});
		expect(rustConst(at, 'crates/a/src/lib.rs', 'WALK_SPEED')).toBe(42);
		expect(() => rustConst(at, 'crates/a/src/lib.rs', 'OLD')).toThrow(/no longer defines/);
	});

	test('is an error when it is neither defined nor re-exported', () => {
		const at = tree({
			'crates/a/src/lib.rs': 'pub use b::sheet::{RUN_SPEED};\nconst WALK_SPEED: f32 = 1.0;\n',
		});
		expect(() => rustConst(at, 'crates/a/src/lib.rs', 'WALK_SPEED')).toThrow(
			/no longer defines or re-exports pub const WALK_SPEED/,
		);
	});
});
