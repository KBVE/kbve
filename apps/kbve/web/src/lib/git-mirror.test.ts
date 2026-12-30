import { describe, expect, it } from 'vitest';
import { publicCodeRepository, type MirrorRepo } from './git-mirror';

const repo = (name: string, path: string, files: string[] = []): MirrorRepo => ({
	repo: name,
	path,
	description: '',
	license: null,
	head: '',
	date: '',
	upstream: null,
	files: files.map((p) => ({ path: p, size: 1 })),
});

const repos = [
	repo('proto', 'schemas/proto', ['kbve/item/v1/item.proto']),
	repo('unreal-ulid', 'unreal/KBVEULID'),
];

describe('publicCodeRepository', () => {
	it('links a mirrored folder to its public copy', () => {
		expect(publicCodeRepository('schemas/proto', repos)).toBe(
			'https://kbve.com/git/kbve/proto/',
		);
		expect(publicCodeRepository('unreal/KBVEULID', repos)).toBe(
			'https://kbve.com/git/kbve/unreal-ulid/',
		);
	});

	it('links a published file to its page', () => {
		expect(
			publicCodeRepository('schemas/proto/kbve/item/v1/item.proto', repos),
		).toBe('https://kbve.com/git/kbve/proto/kbve/item/v1/item.proto/');
	});

	it('falls back to the repo for an unpublished path below it', () => {
		expect(publicCodeRepository('schemas/proto/kbve/item', repos)).toBe(
			'https://kbve.com/git/kbve/proto/',
		);
	});

	it('omits paths that are not mirrored', () => {
		expect(publicCodeRepository('services/graph', repos)).toBeUndefined();
		expect(publicCodeRepository('schemas/proto-x', repos)).toBeUndefined();
		expect(publicCodeRepository('schemas/proto', [])).toBeUndefined();
	});
});
