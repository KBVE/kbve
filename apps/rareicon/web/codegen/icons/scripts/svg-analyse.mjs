/**
 * SVG quality checks shared by audit.mjs and the generators, so the
 * small-size risk a generator acts on (dropping 16px from
 * recommended_sizes) is the one the audit reports.
 */

// Minimal well-formedness check and element walk. Enough XML for icon SVG:
// elements, attributes, comments, CDATA, PIs, doctype, entities.

export function parseXml(src) {
	const elements = [];
	const comments = [];
	const stack = [];
	let i = 0;
	let root = null;
	const err = (m) => {
		throw new Error(`${m} at ${i}`);
	};
	const ENTITY = /^&(?:amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/;
	const checkText = (t, at) => {
		for (let k = 0; k < t.length; k++) {
			if (t[k] === '&' && !ENTITY.test(t.slice(k))) {
				i = at + k;
				err('bad entity');
			}
			if (t[k] === '<') {
				i = at + k;
				err('raw < in text');
			}
		}
	};
	while (i < src.length) {
		const lt = src.indexOf('<', i);
		if (lt === -1) {
			const tail = src.slice(i);
			if (tail.trim() && !stack.length) err('text outside root');
			checkText(tail, i);
			break;
		}
		const text = src.slice(i, lt);
		if (text.trim()) {
			if (!stack.length) err('text outside root');
			checkText(text, i);
			stack[stack.length - 1].hasText = true;
		}
		i = lt;
		if (src.startsWith('<!--', i)) {
			const end = src.indexOf('-->', i + 4);
			if (end === -1) err('unterminated comment');
			comments.push(src.slice(i + 4, end));
			i = end + 3;
			continue;
		}
		if (src.startsWith('<![CDATA[', i)) {
			const end = src.indexOf(']]>', i);
			if (end === -1) err('unterminated CDATA');
			if (stack.length) stack[stack.length - 1].hasText = true;
			i = end + 3;
			continue;
		}
		if (src.startsWith('<?', i)) {
			const end = src.indexOf('?>', i);
			if (end === -1) err('unterminated PI');
			i = end + 2;
			continue;
		}
		if (src.startsWith('<!', i)) {
			const end = src.indexOf('>', i);
			if (end === -1) err('unterminated declaration');
			i = end + 1;
			continue;
		}
		if (src[i + 1] === '/') {
			const m = /^<\/([A-Za-z_][\w:.-]*)\s*>/.exec(src.slice(i));
			if (!m) err('bad close tag');
			const top = stack.pop();
			if (!top || top.name !== m[1]) err(`mismatched </${m[1]}>`);
			i += m[0].length;
			continue;
		}
		const nm = /^<([A-Za-z_][\w:.-]*)/.exec(src.slice(i));
		if (!nm) err('bad tag');
		i += nm[0].length;
		const attrs = {};
		for (;;) {
			const ws = /^\s*/.exec(src.slice(i))[0];
			i += ws.length;
			if (src.startsWith('/>', i) || src[i] === '>') break;
			if (!ws) err('missing space between attributes');
			const am = /^([A-Za-z_][\w:.-]*)\s*=\s*("([^"]*)"|'([^']*)')/.exec(src.slice(i));
			if (!am) err(`bad attribute on <${nm[1]}>`);
			if (am[1] in attrs) err(`duplicate attribute ${am[1]}`);
			const val = am[3] ?? am[4];
			checkText(val.replace(/</g, ''), i);
			if (val.includes('<')) err('raw < in attribute');
			attrs[am[1]] = val
				.replace(/&quot;/g, '"')
				.replace(/&apos;/g, "'")
				.replace(/&lt;/g, '<')
				.replace(/&gt;/g, '>')
				.replace(/&amp;/g, '&');
			i += am[0].length;
		}
		const selfClose = src.startsWith('/>', i);
		i += selfClose ? 2 : 1;
		const el = { name: nm[1], attrs, children: 0, hasText: false, depth: stack.length };
		if (stack.length) stack[stack.length - 1].children++;
		else if (root) err('multiple roots');
		else root = el;
		elements.push(el);
		if (!selfClose) stack.push(el);
	}
	if (stack.length) throw new Error(`unclosed <${stack[stack.length - 1].name}>`);
	if (!root) throw new Error('no root element');
	return { root, elements, comments };
}

// ---------------------------------------------------------------------------
// Path geometry: subpath count and per-subpath bbox (control points included,
// so bboxes are conservative-large; tiny ones are genuinely tiny).

export function pathStats(d) {
	const tokens = d.match(/[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?/g) || [];
	const subs = [];
	let cur = null;
	let x = 0;
	let y = 0;
	let sx = 0;
	let sy = 0;
	let cmd = null;
	let k = 0;
	const add = (px, py) => {
		if (!cur) {
			cur = { minX: px, minY: py, maxX: px, maxY: py };
			subs.push(cur);
		}
		if (px < cur.minX) cur.minX = px;
		if (py < cur.minY) cur.minY = py;
		if (px > cur.maxX) cur.maxX = px;
		if (py > cur.maxY) cur.maxY = py;
	};
	const num = () => parseFloat(tokens[k++]);
	const isNum = () => k < tokens.length && !/^[A-Za-z]$/.test(tokens[k]);
	const ARITY = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 };
	while (k < tokens.length) {
		if (/^[A-Za-z]$/.test(tokens[k])) cmd = tokens[k++];
		else if (!cmd) break;
		const lc = cmd.toLowerCase();
		const rel = cmd !== cmd.toUpperCase();
		if (lc === 'z') {
			x = sx;
			y = sy;
			cmd = null;
			continue;
		}
		if (!isNum()) continue;
		const n = ARITY[lc];
		const v = [];
		for (let j = 0; j < n; j++) v.push(num());
		if (v.some(Number.isNaN)) break;
		const ox = rel ? x : 0;
		const oy = rel ? y : 0;
		switch (lc) {
			case 'm':
				x = ox + v[0];
				y = oy + v[1];
				cur = null;
				add(x, y);
				sx = x;
				sy = y;
				cmd = rel ? 'l' : 'L';
				break;
			case 'l':
			case 't':
				x = ox + v[0];
				y = oy + v[1];
				add(x, y);
				break;
			case 'h':
				x = ox + v[0];
				add(x, y);
				break;
			case 'v':
				y = (rel ? y : 0) + v[0];
				add(x, y);
				break;
			case 'c':
				add(ox + v[0], oy + v[1]);
				add(ox + v[2], oy + v[3]);
				x = ox + v[4];
				y = oy + v[5];
				add(x, y);
				break;
			case 's':
			case 'q':
				add(ox + v[0], oy + v[1]);
				x = ox + v[2];
				y = oy + v[3];
				add(x, y);
				break;
			case 'a': {
				const ex = ox + v[5];
				const ey = oy + v[6];
				add(x - v[0], y - v[1]);
				add(x + v[0], y + v[1]);
				x = ex;
				y = ey;
				add(x, y);
				break;
			}
		}
	}
	return subs;
}

// ---------------------------------------------------------------------------

export const NEUTRAL_PAINT = /^(none|currentcolor|inherit|transparent|context-fill|context-stroke|url\(#.*\))$/i;

export function parseStyle(s) {
	const out = {};
	for (const part of String(s).split(';')) {
		const m = /^\s*([\w-]+)\s*:\s*(.+?)\s*$/.exec(part);
		if (m) out[m[1].toLowerCase()] = m[2];
	}
	return out;
}

export function auditSvg(svgBody, variant) {
	const q = {
		xml_ok: false,
		xml_error: null,
		root_is_svg: false,
		has_xmlns: false,
		has_viewbox: false,
		viewbox: null,
		viewbox_matches_declared: null,
		uses_current_color: false,
		declared_uses_current_color: variant?.render?.uses_current_color ?? null,
		hardcoded_colors: [],
		implicit_black: false,
		stroke_widths: [],
		declared_stroke_width: variant?.render?.stroke_width ?? null,
		stroke_width_matches_declared: null,
		junk: [],
		element_count: 0,
		path_count: 0,
		shape_count: 0,
		subpath_count: 0,
		path_data_length: 0,
		tiny_subpaths: 0,
		min_stroke_px_at_16: null,
		small_size_risk: 'unknown',
		small_size_reasons: [],
		issues: [],
	};
	const body = String(svgBody ?? '').trim();
	if (!body) {
		q.xml_error = 'empty svg_body';
		q.issues.push('empty-svg');
		return q;
	}
	let doc;
	try {
		doc = parseXml(body);
		q.xml_ok = true;
	} catch (e) {
		q.xml_error = e.message;
		q.issues.push('xml-invalid');
		return q;
	}
	const { root, elements, comments } = doc;
	q.root_is_svg = root.name === 'svg';
	if (!q.root_is_svg) q.issues.push('root-not-svg');
	q.has_xmlns = root.attrs.xmlns === 'http://www.w3.org/2000/svg';
	if (!q.has_xmlns) q.issues.push('missing-xmlns');

	const vbRaw = root.attrs.viewBox;
	if (vbRaw) {
		const n = vbRaw.trim().split(/[\s,]+/).map(Number);
		if (n.length === 4 && n.every(Number.isFinite) && n[2] > 0 && n[3] > 0) {
			q.has_viewbox = true;
			q.viewbox = n;
		} else q.issues.push('viewbox-malformed');
	} else q.issues.push('missing-viewbox');
	const dv = variant?.viewbox;
	if (q.viewbox && dv) {
		const want = [dv.min_x ?? 0, dv.min_y ?? 0, dv.width, dv.height];
		q.viewbox_matches_declared = want.every((w, j) => Number(w) === q.viewbox[j]);
		if (!q.viewbox_matches_declared) q.issues.push('viewbox-mismatch');
	}
	const vbW = q.viewbox ? Math.max(q.viewbox[2], q.viewbox[3]) : 24;

	const junk = new Set();
	if (comments.length) junk.add('comments');
	const colors = new Set();
	const strokeWidths = new Set();
	let currentColor = false;
	let rootPaintsFill = false;
	let anyFillAttr = false;
	let totalD = 0;
	let tiny = 0;
	let subCount = 0;
	const tinyLimit = vbW / 16;

	for (const el of elements) {
		q.element_count++;
		const a = el.attrs;
		const st = a.style ? parseStyle(a.style) : {};
		// Generator ids carry the term and variant (`ri-…`), so they cannot
		// collide when two marks are inlined on one page.
		if (a.id && !a.id.startsWith('ri-')) junk.add('id');
		if (a.class) junk.add('class');
		if (a.style) junk.add('style-attr');
		if (a['xmlns:xlink'] || a['xlink:href']) junk.add('xlink');
		if (Object.keys(a).some((k) => /^(sodipodi|inkscape|sketch|figma|data-)/.test(k) || /^xmlns:(sodipodi|inkscape|sketch|dc|cc|rdf)$/.test(k))) junk.add('editor-namespace');
		if (a['xml:space'] || a['enable-background'] || (el === root && a.version)) junk.add('legacy-attr');
		if (a.transform) junk.add('transform');
		if (el === root && (a.width || a.height)) junk.add('fixed-size');
		if (['metadata', 'title', 'desc', 'style', 'script', 'foreignObject'].includes(el.name)) junk.add(el.name === 'script' ? 'script' : el.name);
		if ((el.name === 'g' || el.name === 'defs') && el.children === 0) junk.add(`empty-${el.name}`);
		if (el.name === 'g' && el.children === 1 && !Object.keys(a).length) junk.add('bare-group');
		if (['linearGradient', 'radialGradient', 'pattern', 'mask', 'clipPath', 'filter', 'image'].includes(el.name)) junk.add(`uses-${el.name}`);

		for (const prop of ['fill', 'stroke', 'stop-color', 'color', 'flood-color']) {
			const v = st[prop] ?? a[prop];
			if (v == null) continue;
			if (prop === 'fill') {
				anyFillAttr = true;
				if (el === root && v !== 'none') rootPaintsFill = true;
			}
			if (/currentcolor/i.test(v)) currentColor = true;
			else if (!NEUTRAL_PAINT.test(v.trim())) colors.add(v.trim().toLowerCase());
		}
		const sw = st['stroke-width'] ?? a['stroke-width'];
		if (sw != null) strokeWidths.add(sw);

		if (el.name === 'path' && a.d) {
			q.path_count++;
			totalD += a.d.length;
			const subs = pathStats(a.d);
			subCount += subs.length;
			for (const s of subs) {
				if (Math.max(s.maxX - s.minX, s.maxY - s.minY) < tinyLimit) tiny++;
			}
		} else if (['circle', 'ellipse', 'rect', 'line', 'polyline', 'polygon'].includes(el.name)) {
			q.shape_count++;
			subCount++;
			const r = Number(a.r ?? Math.max(Number(a.rx ?? 0), Number(a.ry ?? 0)));
			if (el.name === 'circle' && r && 2 * r < tinyLimit) tiny++;
			if (el.name === 'rect' && Math.max(Number(a.width ?? 0), Number(a.height ?? 0)) < tinyLimit) tiny++;
			if (a.points) totalD += a.points.length;
		}
	}
	q.junk = [...junk].sort();
	q.hardcoded_colors = [...colors].sort();
	q.uses_current_color = currentColor;
	q.implicit_black = !currentColor && !rootPaintsFill && !anyFillAttr;
	q.stroke_widths = [...strokeWidths];
	q.path_data_length = totalD;
	q.subpath_count = subCount;
	q.tiny_subpaths = tiny;

	if (q.declared_stroke_width != null) {
		q.stroke_width_matches_declared = q.stroke_widths.length
			? q.stroke_widths.every((w) => Number(w) === Number(q.declared_stroke_width))
			: false;
		if (!q.stroke_width_matches_declared) q.issues.push('stroke-width-mismatch');
	}
	const numericSw = q.stroke_widths.map(Number).filter(Number.isFinite);
	if (numericSw.length) q.min_stroke_px_at_16 = +((Math.min(...numericSw) * 16) / vbW).toFixed(2);

	if (q.hardcoded_colors.length) q.issues.push('hardcoded-color');
	if (!currentColor) q.issues.push('no-currentcolor');
	if (q.declared_uses_current_color === true && (!currentColor || q.hardcoded_colors.length)) q.issues.push('render-claims-currentcolor');
	if (q.junk.length) q.issues.push('junk');

	const reasons = [];
	let score = 0;
	if (q.min_stroke_px_at_16 != null && q.min_stroke_px_at_16 < 1) {
		reasons.push(`stroke ${q.min_stroke_px_at_16}px at 16px`);
		score += q.min_stroke_px_at_16 < 0.75 ? 2 : 1;
	}
	if (subCount > 24) {
		reasons.push(`${subCount} subpaths`);
		score += 2;
	} else if (subCount > 12) {
		reasons.push(`${subCount} subpaths`);
		score += 1;
	}
	if (tiny > 6) {
		reasons.push(`${tiny} details under 1/16 of viewBox`);
		score += 2;
	} else if (tiny > 2) {
		reasons.push(`${tiny} details under 1/16 of viewBox`);
		score += 1;
	}
	if (totalD > 4000) {
		reasons.push(`${totalD} chars of path data`);
		score += 1;
	}
	if (q.hardcoded_colors.length > 3) {
		reasons.push(`${q.hardcoded_colors.length} colours`);
		score += 1;
	}
	q.small_size_reasons = reasons;
	q.small_size_risk = score >= 3 ? 'high' : score >= 1 ? 'medium' : 'low';
	if (q.small_size_risk === 'high') q.issues.push('small-size-risk-high');
	return q;
}
