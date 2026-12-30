import { describe, expect, it, vi } from 'vitest';

vi.mock('./reelService', () => ({ formatBytes: (n: number) => `${n} B` }));

import { fileRows, kindOf, options } from './reelFiles';

describe('reel files', () => {
	it('names a file by what it holds', () => {
		expect(kindOf('video/mp4')).toBe('video');
		expect(kindOf('application/zip')).toBe('archive');
		expect(kindOf('application/vnd.rar')).toBe('archive');
		expect(kindOf('text/plain')).toBe('text');
		expect(kindOf('application/octet-stream')).toBe('file');
	});

	it('writes each file with its own download, escaped', () => {
		const html = fileRows(
			{
				id: 't',
				name: 'T',
				archive_name: 't.zip',
				total_bytes: 3,
				expires_at: 0,
				files: [
					{ index: 0, name: 'dir/<a>.mp4', size: 2, content_type: 'video/mp4' },
					{
						index: 1,
						name: 'b.srt',
						size: 1,
						content_type: 'application/x-subrip',
					},
				],
			},
			'f1',
		);
		expect(html).toContain('dir/&lt;a&gt;.mp4');
		expect(html).toContain('aria-label="Download &lt;a&gt;.mp4"');
		expect(html).toMatch(/data-file="1" disabled/);
		expect(html).not.toMatch(/data-file="0" disabled/);
	});

	it('lists a picker, with its none first', () => {
		const html = options([{ index: 2, label: '720p' }], 'Auto');
		expect(html).toBe(
			'<option value="">Auto</option><option value="2">720p</option>',
		);
		expect(options([{ index: 0, label: 'en' }])).toBe(
			'<option value="0">en</option>',
		);
	});
});
