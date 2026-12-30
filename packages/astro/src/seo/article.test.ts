import { describe, expect, it } from 'vitest';
import { ArticleSchema } from '@kbve/proto/article-schema';
import { createSeo, articleHead, articleImage, KBVE_CDN, byline } from './index';

const seo = createSeo({ siteUrl: 'https://example.com', name: 'Example' });

const satire = ArticleSchema.parse({
	title: 'Council votes to delay the vote',
	description: 'None of it happened.',
	kind: 'satire',
	published: '2026-11-19',
	authors: [{ name: 'A Writer' }],
	topics: ['Government'],
	image: { unsplash: 'photo-1620023593001-3394d6297aeb', alt: 'A city at dawn' },
	sources: [{ title: 'Minutes', url: 'https://example.org/minutes' }],
	faq: [{ question: 'Is it real?', answer: 'No.' }],
});

describe('article pages', () => {
	it('declares satire as satire, never as news', () => {
		const graph = seo.page({ pathname: '/stories/delay/', title: satire.title, article: satire, section: 'Satire' });
		const node = graph.find((n) => n['@id'] === 'https://example.com/stories/delay/#article')!;
		expect(node['@type']).toBe('SatiricalArticle');
		expect(node.articleSection).toBe('Satire');
		expect(node.author).toEqual([{ '@type': 'Person', name: 'A Writer' }]);
		expect(node.citation[0].url).toBe('https://example.org/minutes');
		expect(node.image).toMatch(/^https:\/\/images\.unsplash\.com\/photo-1620023593001/);
		expect(graph.some((n) => n['@type'] === 'FAQPage')).toBe(true);
	});

	it('links an @name to its KBVE profile, unless the byline has its own address', () => {
		const graph = seo.page({ pathname: '/stories/delay/', title: satire.title, article: { ...satire, authors: [{ name: '@h0lybyte' }] } });
		const node = graph.find((n) => n['@id'] === 'https://example.com/stories/delay/#article')!;
		expect(node.author).toEqual([{ '@type': 'Person', name: 'h0lybyte', url: 'https://kbve.com/@h0lybyte' }]);
		expect(byline('@h0lybyte', 'https://example.com/me')).toEqual({ name: 'h0lybyte', url: 'https://example.com/me' });
		expect(byline('A Writer')).toEqual({ name: 'A Writer' });
		expect(() => byline('@A Writer')).toThrow('is not a KBVE username');
	});

	it('describes an article by its summary, where it has one', () => {
		expect(articleHead({ ...satire, summary: 'In short.' }).description).toBe('In short.');
		expect(articleHead({ ...satire, summary: 'In short.', seo: { description: 'Said so.' } }).description).toBe('Said so.');
		const graph = createSeo({ name: 'CityVote', siteUrl: 'https://cityvote.com', description: 'x', logo: '/l.png' }).page({ pathname: '/s/', title: 't', article: { ...satire, summary: 'In short.' } });
		expect(JSON.stringify(graph)).toContain('"description":"In short."');
	});

	it('takes seo overrides over what it derives', () => {
		const head = articleHead({ ...satire, seo: { title: 'Shorter', image: 'https://example.com/card.png', noindex: true } });
		expect(head.title).toBe('Shorter');
		expect(head.description).toBe('None of it happened.');
		expect(head.image).toBe('https://example.com/card.png');
		expect(head.imageAlt).toBeUndefined();
		expect(head.noindex).toBe(true);
	});

	it('rejects an image with both an unsplash id and an address', () => {
		const r = ArticleSchema.safeParse({ ...satire, image: { unsplash: 'photo-1', src: 'https://example.com/a.jpg', alt: 'x' } });
		expect(r.success).toBe(false);
	});

	it('asks Wikimedia only for widths it serves', () => {
		const pic = articleImage({ src: 'https://upload.wikimedia.org/wikipedia/commons/thumb/a/ab/X.jpg/1280px-X.jpg' });
		expect(pic.srcset).toContain('/960px-X.jpg 960w');
		expect(pic.srcset).not.toContain('1440px');
	});

	it('serves a cdn: address from the CDN, in the lede and in the head', () => {
		const a = ArticleSchema.parse({ ...satire, image: { src: 'cdn:cityvote/hall.jpg', alt: 'x' } });
		expect(articleImage(a.image!).src).toBe(`${KBVE_CDN}/cityvote/hall.jpg`);
		expect(articleHead(a).image).toBe(`${KBVE_CDN}/cityvote/hall.jpg`);
		expect(articleHead({ ...a, seo: { image: 'cdn:cityvote/card.jpg' } }).image).toBe(`${KBVE_CDN}/cityvote/card.jpg`);
	});
});
