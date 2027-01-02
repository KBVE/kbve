export const PLAY_WIDTH = 1080;
export const SIDEBAR_W = 240;
export const BASE_WIDTH = PLAY_WIDTH + SIDEBAR_W;
export const BASE_HEIGHT = 900;

export const SIDEBAR_X = PLAY_WIDTH + 12;
export const SIDEBAR_PADDING_X = 16;

export const CARD_SIZE = {
	width: 100,
	height: 140,
	radius: 10,
} as const;

export const TABLEAU_FAN_Y = 32;
export const TABLEAU_FAN_Y_DOWN = 18;

export const TOP_ROW_Y = 96;
export const STOCK_X = 60;
export const WASTE_X = STOCK_X + CARD_SIZE.width + 28;
export const FOUNDATION_X_START =
	PLAY_WIDTH - 60 - CARD_SIZE.width * 4 - 24 * 3;
export const FOUNDATION_GAP = CARD_SIZE.width + 24;

export const TABLEAU_X_START = 60;
export const TABLEAU_X_GAP = (PLAY_WIDTH - 120 - CARD_SIZE.width) / 6;
export const TABLEAU_Y = TOP_ROW_Y + CARD_SIZE.height + 52;

export const FONT = {
	serif: '"Cormorant Garamond", "Playfair Display", Georgia, "Times New Roman", serif',
	sans: '"Inter", system-ui, -apple-system, "Segoe UI", Roboto, sans-serif',
	mono: '"JetBrains Mono", "Fira Code", ui-monospace, monospace',
} as const;

export const COLORS = {
	tableEdge: 0x081a12,
	tableTrim: 0xb38b3e,
	tableTrimDark: 0x6e5022,
	background: 0x0d5a35,
	feltCenter: 0x0f6b3f,
	feltEdge: 0x062a18,
	boardFill: 0x0a4f2e,
	boardBorder: 0xb38b3e,
	boardInnerStroke: 0x0d3b24,
	cardFace: 0xffffff,
	cardBack: 0x1e3a8a,
	cardBackPattern: 0x3b82f6,
	cardBorder: 0x111827,
	slot: 0x064529,
	slotBorder: 0x064e36,
	slotHighlight: 0x10b981,
	slotHighlightBorder: 0xfbbf24,
	highlight: 0xfbbf24,
	suitRed: 0xdc2626,
	suitBlack: 0x111827,
	jokerFace: 0x312e81,
	jokerAccent: 0xfbbf24,
	jokerStripe: 0x6366f1,
	jokerRedTint: 0xf87171,
	jokerBlackTint: 0x1f2937,
	winText: '#fbbf24',
	hintText: '#d1d5db',
} as const;

export const BOARD_PADDING = 18;
export const BOARD_RADIUS = 14;

export const TIMING = {
	dealDelay: 30,
	flipMs: 200,
	moveMs: 180,
} as const;

export const SCORE = {
	wasteToTableau: 5,
	wasteToFoundation: 10,
	tableauToFoundation: 15,
	foundationToTableau: -15,
	revealTableau: 5,
	stockRecycle: -100,

	movePerAction: 5,
	undoCost: 5,
} as const;

export const COMBO = {
	windowMs: 4000,
	tiers: [1, 1.5, 2, 3, 5] as const,
} as const;

export const JOKER_MULT_PER_TABLEAU = 0.5;

export const ROUND_BLINDS: readonly number[] = [
	200, 500, 900, 1500, 2400, 3600, 5200, 7200,
];

export const CASH_RATE = 10;

export const STARTING_CASH = 100;

export const HP = {
	start: 20,
	max: 20,
	stockRecyclePenalty: 1,
} as const;

export const STATS = {
	startArmor: 0,
	startAttack: 1,
	armorReduction: 1,
	attackStep: 0.25,
} as const;

export const SHOP_PRICES = {
	jokerMultiplier: 5,
	jokerScoreBoost: 8,
	armorPoint: 6,
	attackPoint: 10,
	healSmall: 3,
	maxHpUp: 12,
} as const;

export const STOCK_DRAW_COUNT = 3;

export const WASTE_FAN_X = 42;

export const SHOP_OFFERS = 3;

export const STORAGE_KEY = 'kbve.solitaire.v1';

export const HUD_COLORS = {
	scoreText: '#fde68a',
	scoreNegative: '#f87171',
	comboText: '#fbbf24',
	comboPulse: '#f59e0b',
	roundText: '#e5e7eb',
	blindText: '#fca5a5',
	cashText: '#86efac',
	hpText: '#fca5a5',
	hpFill: 0xdc2626,
	hpBg: 0x4a1010,
	hudBg: 0x1a2e1d,
	hudBorder: 0xb38b3e,
} as const;
