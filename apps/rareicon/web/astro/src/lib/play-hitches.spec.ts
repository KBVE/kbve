import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { listen, run_name, save } from './play-hitches';

const RUN = { version: '0.1.155', wasm: 'rareicon_bg.0a1b2c3d.wasm', renderer: 'webgpu' };

let saved: { name: string; blob: Blob }[] = [];
let made: Blob | undefined;

beforeEach(() => {
	saved = [];
	vi.useFakeTimers();
	URL.createObjectURL = vi.fn((blob: Blob) => {
		made = blob;
		return 'blob:run';
	}) as typeof URL.createObjectURL;
	URL.revokeObjectURL = vi.fn();
	vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (
		this: HTMLAnchorElement,
	) {
		saved.push({ name: this.download, blob: made! });
	});
});

afterEach(() => {
	vi.restoreAllMocks();
	vi.useRealTimers();
	delete window.rareiconRun;
	delete window.rareiconHitches;
});

const text = (blob: Blob) =>
	new Promise<string>((resolve) => {
		const reader = new FileReader();
		reader.onload = () => resolve(String(reader.result));
		reader.readAsText(blob);
	});

describe('a run', () => {
	it('is named for its build and renderer', () => {
		expect(run_name(RUN)).toBe('hitches-0.1.155-0a1b2c3d-webgpu');
		expect(run_name({ renderer: 'webgl2' })).toBe('hitches-unversioned-unhashed-webgl2');
	});

	it('is saved a record a line, and kept to be saved again', async () => {
		window.rareiconRun = RUN;
		window.rareiconHitches = ['{"ms":20}', '{"ms":30}'];
		expect(save()).toBe(true);
		expect(saved[0]!.name).toBe('hitches-0.1.155-0a1b2c3d-webgpu.jsonl');
		vi.useRealTimers();
		expect(await text(saved[0]!.blob)).toBe('{"ms":20}\n{"ms":30}\n');
		expect(window.rareiconHitches).toHaveLength(2);
	});

	it('with no records saves no file', () => {
		window.rareiconRun = RUN;
		expect(save()).toBe(false);
		window.rareiconHitches = [];
		expect(save()).toBe(false);
		expect(saved).toEqual([]);
	});

	it('is saved once by F9, held or not, and by no other key', () => {
		window.rareiconRun = RUN;
		window.rareiconHitches = ['{}'];
		listen();
		dispatchEvent(new KeyboardEvent('keydown', { code: 'F8' }));
		expect(saved).toHaveLength(0);
		dispatchEvent(new KeyboardEvent('keydown', { code: 'F9' }));
		dispatchEvent(new KeyboardEvent('keydown', { code: 'F9', repeat: true }));
		expect(saved).toHaveLength(1);
	});
});
