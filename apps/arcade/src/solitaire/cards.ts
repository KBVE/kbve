export const enum SuitByte {
	Spades = 0,
	Hearts = 1,
	Diamonds = 2,
	Clubs = 3,
}

export const enum ColorByte {
	Black = 0,
	Red = 1,
}

export type CardByte = number;

const RANK_MASK = 0b0001_1111;
const SUIT_MASK = 0b0110_0000;
const FACE_UP = 0b1000_0000;
export const IDENTITY_MASK = RANK_MASK | SUIT_MASK;
export const IDENTITY_SLOTS = IDENTITY_MASK + 1;

export const SUIT_LABEL = ['spades', 'hearts', 'diamonds', 'clubs'] as const;
export const SUIT_GLYPH = ['♠', '♥', '♦', '♣'] as const;

export const FOUNDATION_SUITS: readonly SuitByte[] = [
	SuitByte.Spades,
	SuitByte.Hearts,
	SuitByte.Diamonds,
	SuitByte.Clubs,
] as const;
export const RANK_LABEL = [
	'A',
	'2',
	'3',
	'4',
	'5',
	'6',
	'7',
	'8',
	'9',
	'10',
	'J',
	'Q',
	'K',
] as const;

export type Suit = (typeof SUIT_LABEL)[number];
export type Color = 'red' | 'black';

export function packCard(
	suit: SuitByte,
	rank: number,
	faceUp = false,
): CardByte {
	return (rank & RANK_MASK) | ((suit & 0b11) << 5) | (faceUp ? FACE_UP : 0);
}

export function getRank(card: CardByte): number {
	return card & RANK_MASK;
}

export function getDisplayRank(card: CardByte): number {
	return getRank(card) + 1;
}

export function getSuit(card: CardByte): SuitByte {
	return ((card & SUIT_MASK) >> 5) as SuitByte;
}

export function isFaceUp(card: CardByte): boolean {
	return (card & FACE_UP) !== 0;
}

export function setFaceUp(card: CardByte, faceUp: boolean): CardByte {
	return faceUp ? card | FACE_UP : card & ~FACE_UP;
}

export function getColor(card: CardByte): ColorByte {
	const suit = getSuit(card);
	return suit === SuitByte.Hearts || suit === SuitByte.Diamonds
		? ColorByte.Red
		: ColorByte.Black;
}

export const JOKER_RANK = 13;

export const BONUS_RANK_A = 14;
export const BONUS_RANK_B = 15;
export const BONUS_RANK = BONUS_RANK_A;

export const enum BonusType {
	HP = 0,
	Cash = 1,
	Reveal = 2,
}

export const BONUS_HP_BYTE: CardByte = (0 << 5) | BONUS_RANK_A;
export const BONUS_HP_BYTE_2: CardByte = (3 << 5) | BONUS_RANK_A;
export const BONUS_CASH_BYTE: CardByte = (1 << 5) | BONUS_RANK_A;
export const BONUS_CASH_BYTE_2: CardByte = (0 << 5) | BONUS_RANK_B;
export const BONUS_REVEAL_BYTE: CardByte = (2 << 5) | BONUS_RANK_A;

export const ALL_BONUS_BYTES: readonly CardByte[] = [
	BONUS_HP_BYTE,
	BONUS_HP_BYTE_2,
	BONUS_CASH_BYTE,
	BONUS_CASH_BYTE_2,
	BONUS_REVEAL_BYTE,
] as const;

const BONUS_TYPE_TABLE: Int8Array = (() => {
	const t = new Int8Array(IDENTITY_SLOTS).fill(-1);
	t[BONUS_HP_BYTE] = BonusType.HP;
	t[BONUS_HP_BYTE_2] = BonusType.HP;
	t[BONUS_CASH_BYTE] = BonusType.Cash;
	t[BONUS_CASH_BYTE_2] = BonusType.Cash;
	t[BONUS_REVEAL_BYTE] = BonusType.Reveal;
	return t;
})();

export function isBonus(card: CardByte): boolean {
	return BONUS_TYPE_TABLE[card & IDENTITY_MASK] >= 0;
}

export function getBonusType(card: CardByte): BonusType {
	const v = BONUS_TYPE_TABLE[card & IDENTITY_MASK];
	return v >= 0 ? (v as BonusType) : BonusType.HP;
}

export const enum MonsterKind {
	Goblin = 0,
	Skeleton = 1,
	Ghoul = 2,
}

export const MONSTER_GOBLIN_BYTE: CardByte = (1 << 5) | BONUS_RANK_B;
export const MONSTER_SKELETON_BYTE: CardByte = (2 << 5) | BONUS_RANK_B;
export const MONSTER_GHOUL_BYTE: CardByte = (3 << 5) | BONUS_RANK_B;

export const ALL_MONSTER_BYTES: readonly CardByte[] = [
	MONSTER_GOBLIN_BYTE,
	MONSTER_SKELETON_BYTE,
	MONSTER_GHOUL_BYTE,
] as const;

const MONSTER_KIND_TABLE: Int8Array = (() => {
	const t = new Int8Array(IDENTITY_SLOTS).fill(-1);
	t[MONSTER_GOBLIN_BYTE] = MonsterKind.Goblin;
	t[MONSTER_SKELETON_BYTE] = MonsterKind.Skeleton;
	t[MONSTER_GHOUL_BYTE] = MonsterKind.Ghoul;
	return t;
})();

export function isMonster(card: CardByte): boolean {
	return MONSTER_KIND_TABLE[card & IDENTITY_MASK] >= 0;
}

export function getMonsterKind(card: CardByte): MonsterKind {
	const v = MONSTER_KIND_TABLE[card & IDENTITY_MASK];
	return v >= 0 ? (v as MonsterKind) : MonsterKind.Goblin;
}

export const JOKER_BLACK_BYTE: CardByte = (SuitByte.Spades << 5) | JOKER_RANK;
export const JOKER_RED_BYTE: CardByte = (SuitByte.Hearts << 5) | JOKER_RANK;

export function isJoker(card: CardByte): boolean {
	return (card & RANK_MASK) === JOKER_RANK;
}

export const enum JokerVariant {
	Wild = 0,
	Multiplier = 1,
	ScoreBoost = 2,
}

export const JOKER_VARIANT_LABEL: Record<JokerVariant, string> = {
	[JokerVariant.Wild]: 'Wild',
	[JokerVariant.Multiplier]: '×1.5 Mult',
	[JokerVariant.ScoreBoost]: '+50 Score',
};

const ID_CACHE: string[] = (() => {
	const out: string[] = new Array(IDENTITY_SLOTS);
	for (let suit = 0; suit < 4; suit++) {
		for (let rank = 0; rank < 13; rank++) {
			const idx = (suit << 5) | rank;
			out[idx] = `${SUIT_LABEL[suit][0].toUpperCase()}-${rank + 1}`;
		}
	}
	out[JOKER_BLACK_BYTE] = 'JOKER-BLACK';
	out[JOKER_RED_BYTE] = 'JOKER-RED';
	out[BONUS_HP_BYTE] = 'BONUS-HP-1';
	out[BONUS_HP_BYTE_2] = 'BONUS-HP-2';
	out[BONUS_CASH_BYTE] = 'BONUS-CASH-1';
	out[BONUS_CASH_BYTE_2] = 'BONUS-CASH-2';
	out[BONUS_REVEAL_BYTE] = 'BONUS-REVEAL';
	out[MONSTER_GOBLIN_BYTE] = 'MONSTER-GOBLIN';
	out[MONSTER_SKELETON_BYTE] = 'MONSTER-SKELETON';
	out[MONSTER_GHOUL_BYTE] = 'MONSTER-GHOUL';
	return out;
})();

export function getCardId(card: CardByte): string {
	return ID_CACHE[card & IDENTITY_MASK];
}

export function getCardIndex(card: CardByte): number {
	return card & IDENTITY_MASK;
}

export function getCardLabel(card: CardByte): string {
	if (isJoker(card)) return 'JOKER';
	return `${RANK_LABEL[getRank(card)]}${SUIT_GLYPH[getSuit(card)]}`;
}

export function buildDeckBytes(): Uint8Array {
	const deck = new Uint8Array(52);
	let i = 0;
	for (let suit = 0; suit < 4; suit++) {
		for (let rank = 0; rank < 13; rank++) {
			deck[i++] = packCard(suit as SuitByte, rank, false);
		}
	}
	return deck;
}

export function shuffleBytes(
	input: Uint8Array,
	rng: () => number = Math.random,
): Uint8Array {
	const out = input.slice();
	for (let i = out.length - 1; i > 0; i--) {
		const j = (rng() * (i + 1)) | 0;
		const tmp = out[i];
		out[i] = out[j];
		out[j] = tmp;
	}
	return out;
}

export interface ByteDeal {
	tableaus: number[][];
	stock: number[];
}

export interface DealOptions {
	withJokers?: boolean;
	withBonuses?: boolean;
	withMonsters?: boolean;
}

export function dealBytes(
	rng: () => number = Math.random,
	options: DealOptions = {},
): ByteDeal {
	const extras: number[] = [];
	if (options.withJokers) {
		extras.push(JOKER_BLACK_BYTE, JOKER_RED_BYTE);
	}
	if (options.withBonuses) {
		for (const b of ALL_BONUS_BYTES) extras.push(b);
	}
	if (options.withMonsters) {
		for (const b of ALL_MONSTER_BYTES) extras.push(b);
	}
	const base = buildDeckBytes();
	let working: Uint8Array;
	if (extras.length > 0) {
		working = new Uint8Array(base.length + extras.length);
		working.set(base, 0);
		for (let i = 0; i < extras.length; i++) {
			working[base.length + i] = extras[i];
		}
	} else {
		working = base;
	}
	const deck = shuffleBytes(working, rng);

	const tableaus: number[][] = new Array(7);
	let cursor = 0;

	for (let col = 0; col < 7; col++) {
		const column: number[] = new Array(col + 1);
		for (let row = 0; row <= col; row++) {
			let card = deck[cursor++];
			if (row === col) card = setFaceUp(card, true);
			column[row] = card;
		}
		tableaus[col] = column;
	}

	const stock: number[] = new Array(deck.length - cursor);
	for (let i = 0; i < stock.length; i++) {
		stock[i] = setFaceUp(deck[cursor + i], false);
	}

	return { tableaus, stock };
}

export interface CardView {
	id: string;
	suit: Suit;
	glyph: string;
	color: Color;
	rank: number;
	label: string;
	faceUp: boolean;
	joker: boolean;
	bonus?: BonusType;
	monster?: MonsterKind;
}

export function toCardView(card: CardByte): CardView {
	const suit = getSuit(card);
	const color = getColor(card) === ColorByte.Red ? 'red' : 'black';
	const bonus = isBonus(card) ? getBonusType(card) : undefined;
	const monster = isMonster(card) ? getMonsterKind(card) : undefined;
	return {
		id: getCardId(card),
		suit: SUIT_LABEL[suit],
		glyph: SUIT_GLYPH[suit],
		color,
		rank: getDisplayRank(card),
		label: getCardLabel(card),
		faceUp: isFaceUp(card),
		joker: isJoker(card),
		bonus,
		monster,
	};
}
