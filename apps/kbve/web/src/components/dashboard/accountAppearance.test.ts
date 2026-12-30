import { describe, expect, it } from 'vitest';
import { ProfileAppearanceSchema } from '@kbve/proto/profile-schema';
import { appearanceBody, draftOf, photoIdFrom } from './accountAppearance';

describe('account appearance', () => {
	it('takes a photo id or its images.unsplash.com URL and nothing else', () => {
		const id = '1594671581654-cc7ed83167bb';
		expect(photoIdFrom(id)).toBe(id);
		expect(
			photoIdFrom(
				` https://images.unsplash.com/photo-${id}?auto=format&w=640 `,
			),
		).toBe(id);
		for (const bad of [
			'https://evil.example/photo-1594671581654-cc7ed83167bb',
			`http://images.unsplash.com/photo-${id}`,
			`https://images.unsplash.com.evil/photo-${id}`,
			'1594671581654-cc7ed83167bb); x',
			'',
		])
			expect(photoIdFrom(bad), bad).toBeNull();
	});

	it('sends only what was filled in, in the shape the service takes', () => {
		const draft = draftOf({});
		draft.photo =
			'https://images.unsplash.com/photo-1594671581654-cc7ed83167bb';
		draft.bio = '  Building games  ';
		draft.accent = '#3a7bd5';
		draft.links.itch = 'kbve';
		draft.links.github = 'kbve';
		const body = appearanceBody(draft);
		expect(body).toEqual({
			banner_photo_id: '1594671581654-cc7ed83167bb',
			bio: 'Building games',
			colors: { accent: '#3a7bd5' },
			links: [
				{ kind: 'github', handle: 'kbve' },
				{ kind: 'itch', handle: 'kbve' },
			],
		});
		expect(ProfileAppearanceSchema.safeParse(body).success).toBe(true);
	});

	it('round-trips what the service returns', () => {
		const saved = {
			banner_photo_id: '1594671581654-cc7ed83167bb',
			status: 'Live',
			colors: { backdrop: '#101418' },
			links: [{ kind: 'bluesky' as const, handle: 'kbve.bsky.social' }],
		};
		expect(appearanceBody(draftOf(saved))).toEqual(saved);
		expect(appearanceBody(draftOf({}))).toEqual({ links: [] });
	});

	it('lets the schema refuse a bad handle rather than dropping it', () => {
		const draft = draftOf({});
		draft.links.x = 'https://evil.example';
		expect(
			ProfileAppearanceSchema.safeParse(appearanceBody(draft)).success,
		).toBe(false);
	});
});
