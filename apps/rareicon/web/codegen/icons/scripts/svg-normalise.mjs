/**
 * The one SVG clean-up every generator runs, and the `render` facts read
 * back from its result.
 *
 * Only rewrites that cannot change how an icon paints happen here. Two
 * things the audit flags are reported and left alone: recolouring a
 * multicolour mark would deface it, and flattening a `transform` needs path
 * maths that arcs do not survive under skew.
 */
import { auditSvg } from './svg-analyse.mjs';

const XMLNS = 'http://www.w3.org/2000/svg';
const EDITOR_PREFIX = /^(sodipodi|inkscape|sketch|figma|serif):/;
const EDITOR_XMLNS = /^xmlns:(sodipodi|inkscape|sketch|figma|serif|dc|cc|rdf)$/;
const DROP_ELEMENTS = new Set(['title', 'desc', 'metadata']);
// Inlined with set:html on the site: nothing that runs, embeds, or navigates.
const UNSAFE_ELEMENTS = new Set(['script', 'foreignobject', 'iframe', 'object', 'embed', 'handler', 'set']);
const LINKS = new Set(['href', 'xlink:href']);

function unsafeElement(el) {
	const name = el.name.toLowerCase();
	if (UNSAFE_ELEMENTS.has(name)) return true;
	const target = (get(el, 'attributeName') ?? '').toLowerCase();
	return name.startsWith('animate') && LINKS.has(target);
}

function unsafeAttr([k, v]) {
	const key = k.toLowerCase();
	return key.startsWith('on') || (LINKS.has(key) && !String(v).trim().startsWith('#'));
}
const SHAPES = new Set(['path', 'circle', 'ellipse', 'rect', 'line', 'polyline', 'polygon']);
const BLACK = /^(#000|#000000|black|rgb\(\s*0\s*,\s*0\s*,\s*0\s*\))$/i;
const NEUTRAL = /^(none|currentcolor|inherit|transparent|context-fill|context-stroke|url\(#.*\))$/i;
const PAINT_PROPS = ['fill', 'stroke', 'stop-color', 'color', 'flood-color'];

function decode(v) {
	return v
		.replace(/&quot;/g, '"')
		.replace(/&apos;/g, "'")
		.replace(/&lt;/g, '<')
		.replace(/&gt;/g, '>')
		.replace(/&amp;/g, '&');
}

function encode(v) {
	return String(v).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;');
}

function parse(src) {
	const root = { name: '#root', attrs: [], children: [] };
	const stack = [root];
	let i = 0;
	while (i < src.length) {
		const lt = src.indexOf('<', i);
		const text = src.slice(i, lt === -1 ? src.length : lt);
		if (text.trim()) stack[stack.length - 1].children.push({ text });
		if (lt === -1) break;
		i = lt;
		if (src.startsWith('<!--', i)) {
			i = src.indexOf('-->', i) + 3;
			continue;
		}
		if (src.startsWith('<![CDATA[', i)) {
			const end = src.indexOf(']]>', i) + 3;
			stack[stack.length - 1].children.push({ text: src.slice(i, end), raw: true });
			i = end;
			continue;
		}
		if (src.startsWith('<?', i) || src.startsWith('<!', i)) {
			i = src.indexOf('>', i) + 1;
			continue;
		}
		if (src[i + 1] === '/') {
			i = src.indexOf('>', i) + 1;
			stack.pop();
			continue;
		}
		const name = /^<([A-Za-z_][\w:.-]*)/.exec(src.slice(i))[1];
		i += name.length + 1;
		const attrs = [];
		const attrRe = /\s*([A-Za-z_][\w:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/y;
		for (;;) {
			attrRe.lastIndex = i;
			const m = attrRe.exec(src);
			if (!m) break;
			attrs.push([m[1], decode(m[2] ?? m[3])]);
			i = attrRe.lastIndex;
		}
		const close = /^\s*(\/?)>/.exec(src.slice(i));
		if (!close) throw new Error(`unparsable tag <${name}> at ${i}`);
		i += close[0].length;
		const el = { name, attrs, children: [] };
		stack[stack.length - 1].children.push(el);
		if (!close[1]) stack.push(el);
	}
	const svg = root.children.find((c) => c.name);
	if (!svg) throw new Error('no root element');
	return svg;
}

function serialise(el) {
	if (!el.name) return el.raw ? el.text : encode(el.text);
	const attrs = el.attrs.map(([k, v]) => ` ${k}="${encode(v)}"`).join('');
	if (!el.children.length) return `<${el.name}${attrs}/>`;
	return `<${el.name}${attrs}>${el.children.map(serialise).join('')}</${el.name}>`;
}

const get = (el, k) => el.attrs.find(([n]) => n === k)?.[1];
const del = (el, k) => {
	el.attrs = el.attrs.filter(([n]) => n !== k);
};
const set = (el, k, v) => {
	const a = el.attrs.find(([n]) => n === k);
	if (a) a[1] = v;
	else el.attrs.push([k, v]);
};

function walk(el, fn) {
	if (!el.name) return;
	fn(el);
	for (const c of el.children) walk(c, fn);
}

function styleProps(s) {
	const out = {};
	for (const part of String(s ?? '').split(';')) {
		const m = /^\s*([\w-]+)\s*:\s*(.+?)\s*$/.exec(part);
		if (m) out[m[1].toLowerCase()] = m[2];
	}
	return out;
}

function hardcodedPaints(svgEl) {
	const colours = new Set();
	let currentColor = false;
	walk(svgEl, (el) => {
		const st = styleProps(get(el, 'style'));
		for (const p of PAINT_PROPS) {
			const v = st[p] ?? get(el, p);
			if (v == null) continue;
			if (/currentcolor/i.test(v)) currentColor = true;
			else if (!NEUTRAL.test(v.trim())) colours.add(v.trim().toLowerCase());
		}
	});
	return { colours: [...colours].sort(), currentColor };
}

function tidy(el, keepClass, usesXlink) {
	el.children = el.children.filter(
		(c) =>
			!c.name || !(DROP_ELEMENTS.has(c.name) || EDITOR_PREFIX.test(c.name) || unsafeElement(c)),
	);
	el.attrs = el.attrs.filter(
		(attr) =>
			!unsafeAttr(attr) &&
			!EDITOR_PREFIX.test(attr[0]) &&
			!EDITOR_XMLNS.test(attr[0]) &&
			!attr[0].startsWith('data-') &&
			attr[0] !== 'xml:space' &&
			!(attr[0] === 'class' && !keepClass) &&
			!(attr[0] === 'xmlns:xlink' && !usesXlink),
	);
	if (el.name === 'path') {
		const d = get(el, 'd');
		if (d != null) set(el, 'd', d.replace(/\s+/g, ' ').trim());
	}
	const kids = [];
	for (const c of el.children) {
		if (!c.name) {
			kids.push(c);
			continue;
		}
		tidy(c, keepClass, usesXlink);
		const elementKids = c.children.filter((k) => k.name).length;
		if ((c.name === 'g' || c.name === 'defs') && !elementKids) continue;
		if (c.name === 'g' && !c.attrs.length) kids.push(...c.children);
		else kids.push(c);
	}
	el.children = kids;
}

// Ids are renumbered in document order under the term and variant, so two
// inlined copies of a gradient-bearing mark on one page cannot resolve each
// other's `url(#…)`, and a re-run renumbers to the same ids.
function prefixIds(svgEl, prefix) {
	const map = new Map();
	walk(svgEl, (el) => {
		const id = get(el, 'id');
		if (id != null && !map.has(id)) map.set(id, `${prefix}${map.size}`);
	});
	if (!map.size) return;
	const swap = (v) =>
		v.replace(/url\(\s*#([^)\s]+)\s*\)/g, (m, id) => (map.has(id) ? `url(#${map.get(id)})` : m));
	walk(svgEl, (el) => {
		for (const a of el.attrs) {
			if (a[0] === 'id') a[1] = map.get(a[1]) ?? a[1];
			else if ((a[0] === 'href' || a[0] === 'xlink:href') && a[1].startsWith('#'))
				a[1] = `#${map.get(a[1].slice(1)) ?? a[1].slice(1)}`;
			else if (a[1].includes('url(')) a[1] = swap(a[1]);
		}
	});
}

/**
 * @param svg      the SVG markup a pack produced
 * @param opts.monochrome  the pack draws in one ink; black paint is then
 *   that ink spelled out and becomes currentColor
 * @param opts.idPrefix    prefix for every id (term and variant ref)
 * @returns { svg, report: { colours, transforms, multicolour, recoloured } }
 */
export function normaliseSvg(svg, { monochrome = true, idPrefix = null } = {}) {
	const root = parse(String(svg).trim());
	let usesXlink = false;
	let hasStyleElement = false;
	walk(root, (el) => {
		if (el.name === 'style') hasStyleElement = true;
		if (el.attrs.some(([k]) => k.startsWith('xlink:'))) usesXlink = true;
	});
	tidy(root, hasStyleElement, usesXlink);

	const width = get(root, 'width');
	const height = get(root, 'height');
	if (!get(root, 'viewBox')) {
		const w = parseFloat(width);
		const h = parseFloat(height);
		if (!(w > 0 && h > 0)) throw new Error('svg has neither viewBox nor a numeric width/height');
		set(root, 'viewBox', `0 0 ${w} ${h}`);
	}
	for (const k of ['width', 'height', 'version', 'enable-background']) del(root, k);
	if (get(root, 'xmlns') !== XMLNS) {
		del(root, 'xmlns');
		root.attrs.unshift(['xmlns', XMLNS]);
	}

	let { colours } = hardcodedPaints(root);
	let recoloured = false;
	if (monochrome && colours.length && colours.every((c) => BLACK.test(c))) {
		walk(root, (el) => {
			for (const a of el.attrs) {
				if ((a[0] === 'fill' || a[0] === 'stroke') && BLACK.test(a[1].trim())) a[1] = 'currentColor';
			}
		});
		recoloured = true;
		colours = hardcodedPaints(root).colours;
	}
	if (idPrefix) prefixIds(root, idPrefix);

	let transforms = 0;
	walk(root, (el) => {
		if (get(el, 'transform') != null || get(el, 'gradientTransform') != null) transforms++;
	});
	return {
		svg: serialise(root),
		report: { colours, transforms, multicolour: colours.length > 1, recoloured },
	};
}

/** Canonical body for duplicate detection: ids renumbered, nothing else. */
export function bodyKey(svg) {
	try {
		return normaliseSvg(svg, { monochrome: false, idPrefix: 'k' }).svg;
	} catch {
		return String(svg).trim();
	}
}

function opacityBelowOne(el) {
	const st = styleProps(get(el, 'style'));
	return ['opacity', 'fill-opacity', 'stroke-opacity'].some((k) => {
		const v = parseFloat(st[k] ?? get(el, k));
		return Number.isFinite(v) && v < 1;
	});
}

// What the shapes actually paint, with fill and stroke inherited down the
// tree. A root `fill="currentColor"` that every path overrides with its own
// colour is not an ink, so attribute presence alone would misreport a
// multicolour mark as recolourable.
function inks(root) {
	const colours = new Set();
	const out = { currentColor: false, paintServer: false, stroked: 0, filled: 0, faded: 0 };
	const ink = (v) => {
		if (!v || v === 'none' || v === 'transparent') return;
		if (/currentcolor/i.test(v)) out.currentColor = true;
		else if (/^url\(/.test(v)) out.paintServer = true;
		else colours.add(v.trim().toLowerCase());
	};
	const visit = (el, fill, stroke, dim) => {
		if (!el.name) return;
		const st = styleProps(get(el, 'style'));
		if (el.name === 'stop') ink(st['stop-color'] ?? get(el, 'stop-color') ?? 'black');
		if (el.name === 'defs' || el.name === 'clipPath' || el.name === 'mask') {
			for (const c of el.children) visit(c, fill, stroke, dim);
			return;
		}
		const f = st.fill ?? get(el, 'fill') ?? fill;
		const s = st.stroke ?? get(el, 'stroke') ?? stroke;
		const d = dim || opacityBelowOne(el);
		if (SHAPES.has(el.name) && !insideDefs.has(el)) {
			if (s && s !== 'none') {
				out.stroked++;
				ink(s);
			}
			if (f !== 'none' && el.name !== 'line') {
				out.filled++;
				ink(f);
			}
			if (d) out.faded++;
		}
		for (const c of el.children) visit(c, f, s, d);
	};
	const insideDefs = new Set();
	walk(root, (el) => {
		if (el.name === 'defs' || el.name === 'clipPath' || el.name === 'mask') {
			for (const c of el.children) walk(c, (k) => insideDefs.add(k));
		}
	});
	visit(root, 'black', null, false);
	return { ...out, colours: [...colours].sort() };
}

const SLUG_STYLE = [
	[/[-_](duotone|twotone)$/, 'duotone'],
	[/[-_](outline|outlined|line|linear|regular)$/, 'outline'],
	[/[-_](fill|filled|solid)$/, 'filled'],
];

/**
 * `render` and `style` read from the normalised SVG instead of assumed from
 * the pack. uses_current_color holds only when no hard-coded paint is left,
 * since otherwise the site's recolour picker silently misses part of it.
 *
 * @param svg        normalised SVG
 * @param base       the pack's render block (stroke fields are kept)
 * @param opts.style the pack's declared style
 * @param opts.deriveStyle  read the style from the SVG (Iconify packs, whose
 *   bundles mix outline, filled and duotone under one label)
 * @param opts.slug  upstream slug, whose suffix names the style when the
 *   pack says so (Material `-outline` glyphs are drawn as filled shapes)
 */
export function deriveRender(svg, base, { style, deriveStyle = false, slug = '' } = {}) {
	const paint = inks(parse(svg));
	const count = paint.colours.length + (paint.currentColor ? 1 : 0);
	const multicolour = count > 1 || paint.paintServer;
	const render = {
		uses_current_color: paint.currentColor && !paint.colours.length && !paint.paintServer,
		monochrome: base.monochrome !== false && !multicolour,
	};
	for (const k of ['stroke_width', 'stroke_cap', 'stroke_join']) {
		if (base[k] !== undefined) render[k] = base[k];
	}
	if (multicolour) render.color_count = count;

	let outStyle = style;
	if (deriveStyle) {
		const hinted = SLUG_STYLE.find(([re]) => re.test(slug))?.[1];
		const drawn =
			paint.faded && paint.faded < paint.stroked + paint.filled
				? 'duotone'
				: paint.stroked
					? 'outline'
					: 'filled';
		outStyle = multicolour ? 'filled' : (hinted ?? drawn);
		if (outStyle === 'duotone') render.monochrome = false;
	}
	return { render, style: outStyle };
}

/**
 * recommended_sizes without 16 when the audit's small-size risk for this
 * SVG is high: those glyphs blur at 16px and belong at relic size.
 */
export function sizesFor(svg, sizes, viewbox) {
	const risk = auditSvg(svg, { viewbox }).small_size_risk;
	return risk === 'high' ? sizes.filter((s) => s !== 16) : sizes;
}
