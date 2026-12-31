import type { Spell } from './sorcery';

/** The shades of each spell's sign. */
export const SIGNS: Record<Spell, readonly [dark: string, mid: string, light: string]> = {
	'blood-spike': ['#4a0a14', '#9c1a2c', '#e0604c'],
	fireball: ['#7a1c04', '#e0641a', '#ffd070'],
	'mending-light': ['#7a5618', '#e0ac3c', '#fff0c0'],
	'frost-nova': ['#123a6a', '#4a98dc', '#e0f6ff'],
	'ice-shard': ['#1c4a66', '#6cc0dc', '#f0fcff'],
	'lightning-bolt': ['#2c2470', '#7c78f0', '#f0f0ff'],
	heal: ['#1e5a24', '#5cc058', '#e0ffd0'],
	'holy-shield': ['#6a5a30', '#d8c078', '#fffbe8'],
	'summon-minion': ['#40301a', '#94703c', '#dcc08c'],
	'venom-bolt': ['#1c4008', '#5ca81c', '#d0f078'],
	ignite: ['#5a1000', '#c83808', '#ffa040'],
	barrier: ['#34186a', '#8c58dc', '#ead8ff'],
	whirlwind: ['#28484a', '#74aca4', '#e4f8f0'],
	cleave: ['#383c44', '#8c94a0', '#eceff4'],
	rally: ['#5a2c14', '#b87838', '#f4d898'],
	enrage: ['#5a0408', '#cc1818', '#ff8c70'],
	'raise-dead': ['#0a3a30', '#2c9c78', '#d0ffe4'],
	'bone-spear': ['#145040', '#b8ac84', '#f8f2d8'],
	'dark-mending': ['#0a3a30', '#a02840', '#b8ffd8'],
	dismiss: ['#143c34', '#6a9c88', '#d8f4e4'],
	'corpse-burst': ['#0c4a3a', '#b02434', '#c8ffd8'],
};
const SPENT = ['#2c2724', '#40382f', '#5c4f42'] as const;
const INK = '#120d0a';

/** How many pixels a sign is drawn each way, and how many it is with the ink about it. */
const DRAWN = 14;
export const EMBLEM = DRAWN + 2;

/** What each is of: `d`, `m` and `l` are its dark, middle and light shades. */
export const ART: Record<Spell, readonly string[]> = {
	'blood-spike': ['......l.......', '......l.......', '.....mlm......', '.....mlm......', '.....mld......', '....mmldd.....', '....mmldd.....', '....mmldd.....', '.m..mmldd..m..', '.dm.mmldd.md..', '..dmmmlddmd...', 'm..dmmldmd..m.', '.dmmmmmmmmmd..', '...ddddddd....'],
	fireball: ['...........d..', '.........dd.d.', '.......dd.md..', '......dmdmd.d.', '....ddmmmmd...', '...dmmmmmd.dd.', '..dmmllmmmdd..', '.dmmllllmmd...', '.dmlllllmmd...', '.dmlllllmd....', '.dmmlllmmd....', '..dmmmmmd.....', '...ddddd......', '..............'],
	'mending-light': ['......l.......', '.l....m....l..', '..m...m...m...', '...m.....m....', '.....mmm......', '....mlllm.....', 'lmm.mlllm.mml.', '....mlllm.....', '.....mmm......', '...m.....m....', '..m...m...m...', '.l....m....l..', '......l.......', '..............'],
	'frost-nova': ['......l.......', '.l..m.l.m..l..', '..l..mlm..l...', '...l..l..l....', '.m..l.l.l..m..', '..m..lll..m...', 'lllllllllllll.', '..m..lll..m...', '.m..l.l.l..m..', '...l..l..l....', '..l..mlm..l...', '.l..m.l.m..l..', '......l.......', '..............'],
	'ice-shard': ['...........ll.', '.........lllm.', '.......lllmm..', '......llmmmd..', '.....llmmmd...', '....llmmmdd...', '...lllmmmd....', '..lllmmmd.....', '..llmmmdd.....', '.lllmmdd......', '.llmmdd....m..', '.lmddd....mlm.', '.ddd.......m..', '..............'],
	'lightning-bolt': ['.......llll...', '......mlll....', '.....mlll.....', '....mlll......', '...mllllll....', '...mmmmlll....', '......mll.....', '.....mll......', '....mllll.....', '....mmmll.....', '.....mll......', '.....ml.......', '....ml........', '....m.........'],
	heal: ['.....dddd.....', '.....mllm.....', '.....mllm.....', '.....mllm.....', '.....mllm.....', 'dmmmmmllmmmmmd', 'dlllllllllllld', 'dlllllllllllld', 'dmmmmmllmmmmmd', '.....mllm.....', '.....mllm.....', '.....mllm.....', '.....mllm.....', '.....dddd.....'],
	'holy-shield': ['mmmmmmmmmmmmm.', 'mddddlllddddm.', 'mddddlllddddm.', 'mdllllllllldm.', 'mdllllllllldm.', 'mddddlllddddm.', 'mddddlllddddm.', '.mdddllldddm..', '.mdddllldddm..', '..mddlllddm...', '...mdllldm....', '....mdldm.....', '.....mmm......', '..............'],
	'summon-minion': ['....mmmmmm....', '....mlmmlm....', '....dmmmmd....', '.lmmmddddmmml.', 'lmmmmmmmmmmmml', 'mmdmmmllmmmdmm', 'mmd.mmmmmm.dmm', 'mmd.dmmmmd.dmm', 'mmd.dmmmmd.dmm', 'mmm.mmddmm.mmm', '.dd.mm..mm.dd.', '....mm..mm....', '...mmm..mmm...', '...ddd..ddd...'],
	'venom-bolt': ['......l.......', '......m.......', '.....mmm......', '....mmmmm.....', '...mmmmmmm....', '..mlllllllm...', '.mlllllllllm..', '.mlddlllddlm..', '.mlddlllddlm..', '.mlllldllllm..', '..mlllllllm...', '..dmldldlmd...', '...ddmmmdd....', '..............'],
	ignite: ['......d.......', '......dd......', '.....dmd......', '....dmmdd.....', '....dmmmd..d..', '.d.dmmmmd.dd..', '.dddmmlmmddd..', '.dmmmllmmmmd..', 'dmmmlllmmlmmd.', 'dmmllllllllmd.', 'dmmlllllllmmd.', '.dmmlllllmmd..', '..dmmmmmmmd...', '...ddddddd....'],
	barrier: ['....mmmmm.....', '..mmd...dmm...', '.md..l....dm..', '.m..l......m..', 'md.l.......dm.', 'm..l........m.', 'm...........m.', 'm.........l.m.', 'md.......l.dm.', '.m......l..m..', '.md....l..dm..', '..mmd...dmm...', '....mmmmm.....', '..............'],
	whirlwind: ['.lmmmmmmmmml..', 'mlllllllllllm.', '.ddmmmmmmmdd..', '..............', '..mlllllllmd..', '...dmmmmmmd...', '..............', '....mlllllmd..', '.....dmmmmd...', '..............', '....mlllm.....', '.....ddd......', '.....mlm......', '......d.......'],
	cleave: ['....mmmmm.....', '..mmllllllm...', '.......mlllm..', '.........lllm.', '..........llm.', '..........mllm', '...........llm', '...........llm', 'd.........mllm', 'dm........llm.', '.dm......lllm.', '..dm...mlllm..', '...mmmllllm...', '.....mmmm.....'],
	rally: ['..........ddd.', '.........dllld', '.........dllld', '.mm.....mdddd.', 'mlmm....mllmd.', '.mlm...mllmmd.', '.mllmmmllmmd..', '..mllllllmmd..', '..dmmllmmmd...', '...ddmmmdd....', '..m..ddd..m...', '..l.......l...', '...l.....l....', '....lllll.....'],
	'raise-dead': ['....mmmmmm....', '...mllllllm...', '..mllllllllm..', '..mlddllddlm..', '..mlddllddlm..', '..mlllddlllm..', '...mllllllm...', '....mldldm....', '.m...mmmm...m.', '.mm........mm.', 'm.mm.mmmm.mm.m', 'mm.mmmmmmmm.mm', '.mmmmddddmmmm.', '..dddd..dddd..'],
	'bone-spear': ['..........mlll', '.........mllll', '.........dllll', '........mlllm.', '.......mllm...', '......mllm....', '.d...mllm.....', '.dd.mllm......', '..dmllm...d...', '...llm...dd...', '.mlllm..dd....', 'mlllllm.......', 'mllmllm.......', '.mm.mm........'],
	'corpse-burst': ['m.....d......m', '.mm...d....mm.', '.mmm..l...mmm.', '..mmm.l..mmm..', '...mmmlmmmm...', '....mlllmm....', 'dd.mmlllllm.dd', '..llllllllll..', 'dd.mlllllmm.dd', '....mmlllm....', '...mmmmlmmm...', '..mmm..l.mmm..', '.mm....d...mm.', 'm......d.....m'],
	'dark-mending': ['..............', '..mmm....mmm..', '.mmmmm..mmmmm.', 'mmmmmmmmmmmmmm', 'mmmmmlllmmmmmm', 'mmmmmlllmmmmmm', 'mmmlllllllmmmm', '.mmlllllllmmm.', '..mmmlllmmmm..', '...mmlllmmm...', '....mmmmmm....', '..d..mmmm..d..', '...d..mm..d...', '....dd..dd....'],
	dismiss: ['......ll......', '......ll......', '......ll......', '......ll......', '...l..ll..l...', '...ll.ll.ll...', '....llllll....', '.....llll.....', '......ll......', '..............', '..mmmmmmmmmm..', '.mmddmmmmddmm.', 'mmddddmmddddmm', 'dddddddddddddd'],
	enrage: ['m...........m.', 'mm.........mm.', 'dmm.mmmmm.mmd.', '.dmmmmmmmmmd..', '..mmmmmmmmm...', '..mddmmmddm...', '..mlddmddlm...', '..mlldmdllm...', '..mmmmmmmmm...', '...mmdddmm....', '...mdldldm....', '...mdddddm....', '....mmmmm.....', '..............'],
};

/** The colour of each pixel of a sign with the ink about it, or null where there is none, row by row from the top. */
export function emblem(of: Spell, can = true): (string | null)[] {
	const shades = can ? SIGNS[of] : SPENT;
	const at = (x: number, y: number) => 'dml'.indexOf(ART[of][y]?.[x] ?? '.');
	return Array.from({ length: EMBLEM * EMBLEM }, (_, i) => {
		const [x, y] = [(i % EMBLEM) - 1, Math.floor(i / EMBLEM) - 1];
		if (at(x, y) >= 0) return shades[at(x, y)];
		return [[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dx, dy]) => at(x + dx, y + dy) >= 0) ? INK : null;
	});
}

const made = new Map<string, HTMLCanvasElement>();
/** A sign as a picture. */
export function stamp(of: Spell, can = true): HTMLCanvasElement {
	const key = `${of} ${can}`;
	const had = made.get(key);
	if (had) return had;
	const to = document.createElement('canvas');
	to.width = to.height = EMBLEM;
	const g = to.getContext('2d')!;
	emblem(of, can).forEach((colour, i) => {
		if (!colour) return;
		g.fillStyle = colour;
		g.fillRect(i % EMBLEM, Math.floor(i / EMBLEM), 1, 1);
	});
	made.set(key, to);
	return to;
}
