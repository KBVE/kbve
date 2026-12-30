// Figures in plain markdown, for .md and .mdx alike:
//   :::figure{align=right credit="Name"}  one image, or several in a row, then the caption

import type { AstroIntegration } from 'astro';
import { KBVE_CDN } from '@kbve/astro/seo/article';
import { figureAlign, figureImage, figureSizes, figureStyle, type Align } from './figure.ts';

type Node = { type: string; children?: Node[]; data?: Record<string, unknown>; [k: string]: any };
type Attrs = Record<string, string | null | undefined>;

const ATTRS = ['align', 'ratio', 'position', 'width', 'height', 'credit', 'creditUrl', 'license'];

const text = (value: string): Node => ({ type: 'text', value });
const blank = (n: Node) => n.type === 'break' || (n.type === 'text' && !n.value.trim());

// A paragraph's images when it holds nothing else.
function images(p: Node): Node[] {
	if (p.type !== 'paragraph') return [];
	const inner = (p.children ?? []).filter((n) => !blank(n));
	return inner.every((n) => n.type === 'image') ? inner : [];
}

function picture(image: Node, align: Align, attrs: Attrs, across: number): Node {
	if (!image.alt) throw new Error(`figure image ${image.url} has no alt text`);
	const pic = figureImage(image.url);
	const sizes = figureSizes(align, across);
	const props: Attrs = { loading: 'lazy', decoding: 'async', style: across > 1 ? figureStyle({ position: attrs.position }) : figureStyle(attrs) };
	if (pic.srcset) Object.assign(props, { srcset: pic.srcset, sizes });
	Object.assign(props, { width: attrs.width, height: attrs.height });
	for (const k of Object.keys(props)) if (props[k] == null) delete props[k];
	return { type: 'image', url: pic.src, alt: image.alt, title: null, data: { hProperties: props } };
}

function credit(a: Attrs): Node[] {
	if (!a.credit) return [];
	const name = a.creditUrl
		? { type: 'link', url: a.creditUrl, children: [text(a.credit)], data: { hProperties: { rel: 'nofollow noopener noreferrer external' } } }
		: text(a.credit);
	return [{ type: 'paragraph', data: { hName: 'small' }, children: [text('Photograph: '), name, ...(a.license ? [text(` (${a.license})`)] : [])] }];
}

function figure(pics: Node[], caption: Node[], attrs: Attrs): Node {
	const row = pics.length > 1;
	const align = figureAlign(attrs.align ?? (row ? 'wide' : undefined));
	const drawn = pics.map((p) => picture(p, align, attrs, pics.length));
	const said = [...caption, ...credit(attrs)];
	const className = ['fig', `fig--${align}`, ...(!row && attrs.ratio ? ['fig--crop'] : [])];
	const style = row ? figureStyle({ ratio: attrs.ratio }) : undefined;
	return {
		type: 'blockquote',
		data: { hName: 'figure', hProperties: { className, ...(style && { style }) } },
		children: [
			...(row ? [{ type: 'blockquote', data: { hName: 'div', hProperties: { className: ['fig__row'] } }, children: drawn }] : drawn),
			...(said.length ? [{ type: 'blockquote', data: { hName: 'figcaption' }, children: said }] : []),
		],
	};
}

const at = (ctx: any, message: string) => new Error(`${ctx.fileURL?.pathname.split('/stories/').pop() ?? 'story'}: ${message}`);

function placed<T>(ctx: any, build: () => T): T {
	try {
		return build();
	} catch (e) {
		throw at(ctx, (e as Error).message);
	}
}

// Text directives are not used here, so ":word" in prose is put back as written.
const asWritten = (node: Node, ctx: any) => {
	const { start, end } = node.position ?? {};
	return text(start ? ctx.source.slice(start.offset, end.offset) : `:${node.name}`);
};

export const figureDirective = {
	name: 'figure-directive',
	options: { position: true },
	containerDirective(node: Node, ctx: any) {
		if (node.name !== 'figure') throw at(ctx, `:::${node.name} is not a directive; only :::figure is`);
		const attrs: Attrs = node.attributes ?? {};
		const stray = Object.keys(attrs).find((k) => !ATTRS.includes(k));
		if (stray) throw at(ctx, `:::figure has no "${stray}"; it takes ${ATTRS.join(', ')}`);
		const body = node.children ?? [];
		const pics = body.flatMap(images);
		if (!pics.length) throw at(ctx, ':::figure needs an image on a line of its own');
		const caption = body.filter((n) => !images(n).length);
		return placed(ctx, () => figure(pics, caption, attrs));
	},
	leafDirective(node: Node, ctx: any) {
		throw at(ctx, `::${node.name} is not a directive; a figure opens with three colons`);
	},
	textDirective: asWritten,
	// A lone image in the story's own flow is an inline figure, its title the caption.
	paragraph(node: Node, ctx: any) {
		const pics = images(node);
		if (pics.length !== 1 || ctx.parent(node)?.type !== 'root') return;
		const caption = pics[0].title ? [{ type: 'paragraph', children: [text(pics[0].title)] }] : [];
		return placed(ctx, () => figure(pics, caption, {}));
	},
};

// Images the directive does not draw, such as one inside a sentence or a list.
export const imageAddress = {
	// Rendered markdown is cached by the config, so a moved CDN has to show in it.
	name: `image-address ${KBVE_CDN}`,
	image(node: Node, ctx: any) {
		const { src } = placed(ctx, () => figureImage(node.url));
		if (src !== node.url) ctx.setField(node, 'url', src);
	},
};

export default function figures(): AstroIntegration {
	return {
		name: 'cityvote-figures',
		hooks: {
			'astro:config:setup': ({ config }) => {
				const { options } = config.markdown.processor as any;
				options.features.directive = true;
				options.mdastPlugins.push(figureDirective, imageAddress);
			},
		},
	};
}
