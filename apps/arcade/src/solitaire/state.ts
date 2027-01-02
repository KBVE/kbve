import {
	BonusType,
	dealBytes,
	FOUNDATION_SUITS,
	getBonusType,
	getCardIndex,
	getDisplayRank,
	getMonsterKind,
	getSuit,
	IDENTITY_MASK,
	isBonus,
	isFaceUp,
	isJoker,
	isMonster,
	JokerVariant,
	MonsterKind,
	setFaceUp,
	type CardByte,
} from './cards';
import {
	canDropOnFoundation,
	canDropOnTableau,
	isWin,
	movableRun,
} from './rules';
import {
	CASH_RATE,
	COMBO,
	HP,
	JOKER_MULT_PER_TABLEAU,
	ROUND_BLINDS,
	SCORE,
	STARTING_CASH,
	STATS,
	STOCK_DRAW_COUNT,
	STORAGE_KEY,
} from './config';

const SNAPSHOT_HEADER = 13;

interface ScoreSnapshot {
	score: number;
	combo: number;
	comboMultiplier: number;
	lastFoundationAt: number;
	moves: number;
	scoredCards: number[];
}

export interface MonsterState {
	kind: MonsterKind;
	name: string;
	hp: number;
	maxHp: number;
	atk: number;
	engaged: boolean;
}

export const MONSTER_KIND_PRESETS: Record<
	MonsterKind,
	Omit<MonsterState, 'engaged'>
> = {
	[MonsterKind.Goblin]: {
		kind: MonsterKind.Goblin,
		name: 'Goblin',
		hp: 2,
		maxHp: 2,
		atk: 1,
	},
	[MonsterKind.Skeleton]: {
		kind: MonsterKind.Skeleton,
		name: 'Skeleton',
		hp: 4,
		maxHp: 4,
		atk: 2,
	},
	[MonsterKind.Ghoul]: {
		kind: MonsterKind.Ghoul,
		name: 'Ghoul',
		hp: 6,
		maxHp: 6,
		atk: 3,
	},
};

export interface RunRecord {
	bestScore: number;
	bestRound: number;
	totalRuns: number;
}

const EMPTY_RUN: RunRecord = {
	bestScore: 0,
	bestRound: 0,
	totalRuns: 0,
};

export class GameState {
	stock: number[] = [];
	waste: number[] = [];
	foundations: number[][] = [[], [], [], []];
	tableaus: number[][] = [[], [], [], [], [], [], []];

	score = 0;
	combo = 0;
	comboMultiplier = 1;
	moves = 0;
	private lastFoundationAt = 0;
	private stockCycles = 0;
	private scoredCards: Set<number> = new Set();
	private tableauJokerCount = 0;
	private tableauScoreBoost = 0;

	round = 1;
	blind = ROUND_BLINDS[0];
	cash = STARTING_CASH;
	hp: number = HP.start;
	maxHp: number = HP.max;
	armor: number = STATS.startArmor;
	attack: number = STATS.startAttack;
	jokerVariants: Map<number, JokerVariant> = new Map();
	monsters: Map<number, MonsterState> = new Map();
	peekedCards: Set<number> = new Set();
	frozenCards: Set<number> = new Set();
	ownedJokerVariants: JokerVariant[] = [];
	betweenRounds = false;
	gameOver = false;

	bestRecord: RunRecord = { ...EMPTY_RUN };

	private history: Uint8Array[] = [];
	private scoreHistory: ScoreSnapshot[] = [];
	private static readonly MAX_HISTORY = 256;

	constructor() {
		this.bestRecord = loadBestRecord();
	}

	reset(rng?: () => number) {
		const { tableaus, stock } = dealBytes(rng, {
			withJokers: true,
			withBonuses: true,
			withMonsters: true,
		});
		this.tableaus = tableaus;
		this.stock = stock;
		this.waste = [];
		this.foundations = [[], [], [], []];
		this.history = [];
		this.scoreHistory = [];

		this.score = 0;
		this.combo = 0;
		this.comboMultiplier = 1;
		this.moves = 0;
		this.lastFoundationAt = 0;
		this.stockCycles = 0;
		this.scoredCards.clear();
		this.peekedCards.clear();
		this.frozenCards.clear();

		this.jokerVariants.clear();
		const dealtJokerIndices: number[] = [];
		for (const col of this.tableaus) {
			for (const c of col) {
				if (isJoker(c)) dealtJokerIndices.push(getCardIndex(c));
			}
		}
		for (const c of this.stock) {
			if (isJoker(c)) dealtJokerIndices.push(getCardIndex(c));
		}
		for (let i = 0; i < dealtJokerIndices.length; i++) {
			const variant = this.ownedJokerVariants[i] ?? JokerVariant.Wild;
			this.jokerVariants.set(dealtJokerIndices[i], variant);
		}

		this.monsters.clear();
		this.seedMonstersFromPile(this.stock);
		this.seedMonstersFromPile(this.waste);
		for (const col of this.tableaus) this.seedMonstersFromPile(col);

		this.recomputeTableauJokerStats();
	}

	private seedMonstersFromPile(pile: number[]) {
		for (const c of pile) {
			if (!isMonster(c)) continue;
			const idx = getCardIndex(c);
			if (this.monsters.has(idx)) continue;
			const kind = getMonsterKind(c);
			const preset = MONSTER_KIND_PRESETS[kind];
			this.monsters.set(idx, { ...preset, engaged: false });
		}
	}

	private recomputeTableauJokerStats() {
		let count = 0;
		let boost = 0;
		for (const col of this.tableaus) {
			for (const c of col) {
				if (!isJoker(c)) continue;
				count += 1;
				const variant =
					this.jokerVariants.get(getCardIndex(c)) ??
					JokerVariant.Wild;
				if (variant === JokerVariant.ScoreBoost) boost += 50;
			}
		}
		this.tableauJokerCount = count;
		this.tableauScoreBoost = boost;
	}

	private onTableauJokerAdded(card: CardByte) {
		if (!isJoker(card)) return;
		this.tableauJokerCount += 1;
		const variant =
			this.jokerVariants.get(getCardIndex(card)) ?? JokerVariant.Wild;
		if (variant === JokerVariant.ScoreBoost) this.tableauScoreBoost += 50;
	}

	private onTableauJokerRemoved(card: CardByte) {
		if (!isJoker(card)) return;
		this.tableauJokerCount -= 1;
		const variant =
			this.jokerVariants.get(getCardIndex(card)) ?? JokerVariant.Wild;
		if (variant === JokerVariant.ScoreBoost) this.tableauScoreBoost -= 50;
	}

	bindMonstersFromNpcs(
		assignments: Partial<
			Record<MonsterKind, { name: string; hp: number; atk: number }>
		>,
	) {
		for (const [idx, mob] of this.monsters) {
			const a = assignments[mob.kind];
			if (!a) continue;
			mob.name = a.name;
			mob.maxHp = a.hp;
			mob.hp = a.hp;
			mob.atk = a.atk;
			this.monsters.set(idx, mob);
		}
	}

	resetRun(rng?: () => number) {
		this.round = 1;
		this.blind = ROUND_BLINDS[0];
		this.cash = STARTING_CASH;
		this.hp = HP.start;
		this.maxHp = HP.max;
		this.armor = STATS.startArmor;
		this.attack = STATS.startAttack;
		this.ownedJokerVariants = [];
		this.gameOver = false;
		this.betweenRounds = false;
		this.bestRecord.totalRuns += 1;
		saveBestRecord(this.bestRecord);
		this.reset(rng);
	}

	damage(amount: number) {
		const reduced = Math.max(1, amount - this.armor * STATS.armorReduction);
		this.hp = Math.max(0, this.hp - reduced);
		if (this.hp === 0 && !this.gameOver) {
			this.declareGameOver();
		}
	}

	heal(amount: number) {
		this.hp = Math.min(this.maxHp, this.hp + amount);
	}

	finishRound() {
		this.cash += Math.floor(this.score / CASH_RATE);
		this.bestRecord.bestScore = Math.max(
			this.bestRecord.bestScore,
			this.score,
		);
		this.bestRecord.bestRound = Math.max(
			this.bestRecord.bestRound,
			this.round,
		);
		saveBestRecord(this.bestRecord);
		this.betweenRounds = true;
	}

	advanceRound(rng?: () => number) {
		this.round += 1;
		this.blind = blindForRound(this.round);
		this.betweenRounds = false;
		this.reset(rng);
	}

	declareGameOver() {
		this.gameOver = true;
		this.bestRecord.bestScore = Math.max(
			this.bestRecord.bestScore,
			this.score,
		);
		this.bestRecord.bestRound = Math.max(
			this.bestRecord.bestRound,
			this.round,
		);
		saveBestRecord(this.bestRecord);
	}

	snapshot(): Uint8Array {
		let total = SNAPSHOT_HEADER + this.stock.length + this.waste.length;
		for (let i = 0; i < 4; i++) total += this.foundations[i].length;
		for (let i = 0; i < 7; i++) total += this.tableaus[i].length;
		const out = new Uint8Array(total);
		out[0] = this.stock.length;
		out[1] = this.waste.length;
		for (let i = 0; i < 4; i++) out[2 + i] = this.foundations[i].length;
		for (let i = 0; i < 7; i++) out[6 + i] = this.tableaus[i].length;

		let cursor = SNAPSHOT_HEADER;
		for (const c of this.stock) out[cursor++] = c;
		for (const c of this.waste) out[cursor++] = c;
		for (let f = 0; f < 4; f++) {
			for (const c of this.foundations[f]) out[cursor++] = c;
		}
		for (let t = 0; t < 7; t++) {
			for (const c of this.tableaus[t]) out[cursor++] = c;
		}
		return out;
	}

	restore(snap: Uint8Array) {
		const stockLen = snap[0];
		const wasteLen = snap[1];

		let cursor = SNAPSHOT_HEADER;
		this.stock = new Array(stockLen);
		for (let i = 0; i < stockLen; i++) this.stock[i] = snap[cursor++];
		this.waste = new Array(wasteLen);
		for (let i = 0; i < wasteLen; i++) this.waste[i] = snap[cursor++];
		for (let f = 0; f < 4; f++) {
			const len = snap[2 + f];
			const arr = new Array<number>(len);
			for (let i = 0; i < len; i++) arr[i] = snap[cursor++];
			this.foundations[f] = arr;
		}
		for (let t = 0; t < 7; t++) {
			const len = snap[6 + t];
			const arr = new Array<number>(len);
			for (let i = 0; i < len; i++) arr[i] = snap[cursor++];
			this.tableaus[t] = arr;
		}
		this.recomputeTableauJokerStats();
	}

	private snapshotScore(): ScoreSnapshot {
		return {
			score: this.score,
			combo: this.combo,
			comboMultiplier: this.comboMultiplier,
			lastFoundationAt: this.lastFoundationAt,
			moves: this.moves,
			scoredCards: Array.from(this.scoredCards),
		};
	}

	private restoreScore(s: ScoreSnapshot) {
		this.score = s.score;
		this.combo = s.combo;
		this.comboMultiplier = s.comboMultiplier;
		this.lastFoundationAt = s.lastFoundationAt;
		this.moves = s.moves;
		this.scoredCards = new Set(s.scoredCards);
	}

	private pushHistory() {
		this.history.push(this.snapshot());
		this.scoreHistory.push(this.snapshotScore());
		if (this.history.length > GameState.MAX_HISTORY) {
			this.history.shift();
			this.scoreHistory.shift();
		}
	}

	undo(): boolean {
		const snap = this.history.pop();
		const score = this.scoreHistory.pop();
		if (!snap || !score) return false;
		this.restore(snap);
		this.restoreScore(score);
		this.score -= SCORE.undoCost;
		return true;
	}

	canUndo(): boolean {
		return this.history.length > 0;
	}

	private applyScore(points: number, isFoundation: boolean) {
		let delta: number;
		if (isFoundation && points > 0) {
			const now = nowMs();
			if (now - this.lastFoundationAt < COMBO.windowMs) {
				this.combo += 1;
			} else {
				this.combo = 1;
			}
			this.lastFoundationAt = now;
			const tierIdx = Math.min(this.combo - 1, COMBO.tiers.length - 1);
			this.comboMultiplier = COMBO.tiers[tierIdx];

			const jokerMult =
				1 + this.tableauJokerCount * JOKER_MULT_PER_TABLEAU;
			const base = points + this.tableauScoreBoost;
			delta = Math.round(
				base * this.comboMultiplier * jokerMult * this.attack,
			);
		} else {
			this.combo = 0;
			this.comboMultiplier = 1;
			delta = points;
		}
		this.score = this.score + delta - SCORE.movePerAction;
		this.moves += 1;
		this.maybeClearFreezeAtEndgame();
	}

	drawFromStock(): boolean {
		if (this.stock.length === 0 && this.waste.length === 0) {
			this.maybeClearFreezeAtEndgame();
			return false;
		}
		this.pushHistory();

		let recyclePoints = 0;
		let recycleHp = 0;
		if (this.waste.length > 0) {
			const wasEmpty = this.stock.length === 0;
			const returned = this.waste.map((c) => setFaceUp(c, false));
			this.waste = [];
			this.stock = [...returned, ...this.stock];
			if (wasEmpty) {
				this.stockCycles += 1;
				if (this.stockCycles > 1) {
					recyclePoints = SCORE.stockRecycle;
					recycleHp = HP.stockRecyclePenalty;
				}
			}
		}

		if (this.stock.length === 0) {
			this.applyScore(recyclePoints, false);
			if (recycleHp) this.damage(recycleHp);
			return true;
		}

		const drawCount = Math.min(STOCK_DRAW_COUNT, this.stock.length);
		for (let i = 0; i < drawCount; i++) {
			const c = this.stock.pop()!;
			this.waste.push(setFaceUp(c, true));
		}
		this.divertMonstersFromWaste();
		this.rotateFreeze();
		while (this.waste.length < STOCK_DRAW_COUNT && this.stock.length > 0) {
			const c = setFaceUp(this.stock.pop()!, true);
			if (isMonster(c)) {
				this.placeMonsterInTableau(c);
			} else {
				this.waste.push(c);
			}
		}
		this.applyScore(recyclePoints, false);
		if (recycleHp) this.damage(recycleHp);
		return true;
	}

	private divertMonstersFromWaste() {
		for (let i = this.waste.length - 1; i >= 0; i--) {
			const c = this.waste[i];
			if (!isMonster(c)) continue;
			this.waste.splice(i, 1);
			this.placeMonsterInTableau(c);
		}
	}

	private rotateFreeze() {
		this.frozenCards.clear();
		if (this.stock.length === 0 && this.waste.length === 0) return;
		const candidates: number[] = [];
		for (const col of this.tableaus) {
			for (const c of col) {
				if (!isFaceUp(c)) continue;
				if (isMonster(c)) continue;
				candidates.push(c & IDENTITY_MASK);
			}
		}
		if (candidates.length === 0) return;
		const pick = candidates[Math.floor(Math.random() * candidates.length)];
		this.frozenCards.add(pick);
	}

	isFrozen(idx: number): boolean {
		return this.frozenCards.has(idx);
	}

	private maybeClearFreezeAtEndgame(): boolean {
		if (this.frozenCards.size === 0) return false;
		if (this.stock.length > 0 || this.waste.length > 0) return false;
		this.frozenCards.clear();
		return true;
	}

	private runHasFrozen(run: number[]): boolean {
		for (const c of run) {
			if (this.frozenCards.has(c & IDENTITY_MASK)) return true;
		}
		return false;
	}

	private placeMonsterInTableau(card: CardByte) {
		const placed = setFaceUp(card, true);
		let target = 0;
		for (let col = 1; col < 7; col++) {
			if (this.tableaus[col].length < this.tableaus[target].length) {
				target = col;
			}
		}
		this.tableaus[target].push(placed);
		const idx = placed & IDENTITY_MASK;
		const mob = this.monsters.get(idx);
		if (mob && !mob.engaged) {
			mob.engaged = true;
			this.damage(mob.atk);
		}
	}

	moveWasteToTableau(toCol: number, wasteIdx?: number): boolean {
		const idx = wasteIdx ?? this.waste.length - 1;
		const c = this.waste[idx];
		if (c === undefined) return false;
		if (!canDropOnTableau(c, this.tableaus[toCol])) return false;
		this.pushHistory();
		this.waste.splice(idx, 1);
		this.tableaus[toCol].push(c);
		this.onTableauJokerAdded(c);
		this.applyScore(SCORE.wasteToTableau, false);
		return true;
	}

	moveWasteToFoundation(foundIdx: number, wasteIdx?: number): boolean {
		const idx = wasteIdx ?? this.waste.length - 1;
		const c = this.waste[idx];
		if (c === undefined) return false;
		if (getSuit(c) !== FOUNDATION_SUITS[foundIdx]) return false;
		if (!canDropOnFoundation(c, this.foundations[foundIdx])) return false;
		this.pushHistory();
		this.waste.splice(idx, 1);
		this.foundations[foundIdx].push(c);
		const cardIdx = c & IDENTITY_MASK;
		const firstTime = !this.scoredCards.has(cardIdx);
		this.applyScore(firstTime ? SCORE.wasteToFoundation : 0, firstTime);
		if (firstTime) this.scoredCards.add(cardIdx);
		return true;
	}

	moveTableauRun(
		fromCol: number,
		fromCardIndex: number,
		toCol: number,
	): boolean {
		if (fromCol === toCol) return false;
		const run = movableRun(this.tableaus[fromCol], fromCardIndex);
		if (!run) return false;
		this.maybeClearFreezeAtEndgame();
		if (this.runHasFrozen(run)) return false;
		const bottom = run[0];
		if (!canDropOnTableau(bottom, this.tableaus[toCol])) return false;

		this.pushHistory();
		this.tableaus[fromCol].splice(fromCardIndex);
		for (const card of run) this.tableaus[toCol].push(card);
		const flipped = this.flipExposedTop(fromCol);
		const points = flipped ? SCORE.revealTableau : 0;
		this.applyScore(points, false);
		return true;
	}

	moveTableauToFoundation(fromCol: number, foundationIdx: number): boolean {
		const col = this.tableaus[fromCol];
		const c = col[col.length - 1];
		if (c === undefined || !isFaceUp(c)) return false;
		this.maybeClearFreezeAtEndgame();
		if (this.frozenCards.has(c & IDENTITY_MASK)) return false;
		if (getSuit(c) !== FOUNDATION_SUITS[foundationIdx]) return false;
		if (!canDropOnFoundation(c, this.foundations[foundationIdx]))
			return false;

		this.pushHistory();
		col.pop();
		this.foundations[foundationIdx].push(c);
		const flipped = this.flipExposedTop(fromCol);
		const cardIdx = c & IDENTITY_MASK;
		const firstTime = !this.scoredCards.has(cardIdx);
		const points =
			(firstTime ? SCORE.tableauToFoundation : 0) +
			(flipped ? SCORE.revealTableau : 0);
		this.applyScore(points, firstTime);
		if (firstTime) this.scoredCards.add(cardIdx);
		return true;
	}

	moveFoundationToTableau(foundationIdx: number, toCol: number): boolean {
		const f = this.foundations[foundationIdx];
		const c = f[f.length - 1];
		if (c === undefined) return false;
		if (!canDropOnTableau(c, this.tableaus[toCol])) return false;

		this.pushHistory();
		f.pop();
		this.tableaus[toCol].push(c);
		this.onTableauJokerAdded(c);
		this.applyScore(SCORE.foundationToTableau, false);
		return true;
	}

	private flipExposedTop(col: number): boolean {
		const top = this.tableaus[col][this.tableaus[col].length - 1];
		if (top !== undefined && !isFaceUp(top)) {
			const flipped = setFaceUp(top, true);
			this.tableaus[col][this.tableaus[col].length - 1] = flipped;
			if (isMonster(flipped)) {
				const idx = flipped & IDENTITY_MASK;
				const mob = this.monsters.get(idx);
				if (mob && !mob.engaged) {
					mob.engaged = true;
					this.damage(mob.atk);
				}
			}
			return true;
		}
		return false;
	}

	attackMonster(col: number): boolean {
		const pile = this.tableaus[col];
		const top = pile[pile.length - 1];
		if (top === undefined || !isFaceUp(top) || !isMonster(top))
			return false;
		const idx = top & IDENTITY_MASK;
		const mob = this.monsters.get(idx);
		if (!mob) return false;

		this.pushHistory();
		const dmg = Math.max(1, Math.floor(this.attack));
		mob.hp = Math.max(0, mob.hp - dmg);

		const points = SCORE.wasteToTableau;
		if (mob.hp === 0) {
			pile.pop();
			this.monsters.delete(idx);
			this.flipExposedTop(col);
			this.applyScore(points + mob.maxHp * 5, false);
		} else {
			this.applyScore(points, false);
		}
		return true;
	}

	activateBonusFromWaste(wasteIdx: number): boolean {
		const c = this.waste[wasteIdx];
		if (c === undefined || !isBonus(c)) return false;
		this.pushHistory();
		this.waste.splice(wasteIdx, 1);
		this.applyBonusEffect(getBonusType(c));
		this.applyScore(0, false);
		return true;
	}

	activateBonusFromTableau(col: number): boolean {
		const pile = this.tableaus[col];
		const c = pile[pile.length - 1];
		if (c === undefined || !isFaceUp(c) || !isBonus(c)) return false;
		this.maybeClearFreezeAtEndgame();
		if (this.frozenCards.has(c & IDENTITY_MASK)) return false;
		this.pushHistory();
		pile.pop();
		this.applyBonusEffect(getBonusType(c));
		this.flipExposedTop(col);
		this.applyScore(0, false);
		return true;
	}

	private applyBonusEffect(type: BonusType) {
		switch (type) {
			case BonusType.HP:
				this.heal(5);
				break;
			case BonusType.Cash:
				this.cash += 5;
				break;
			case BonusType.Reveal:
				this.revealRandomHiddenCard();
				break;
		}
	}

	private revealRandomHiddenCard() {
		const candidates: number[] = [];
		for (let col = 0; col < 7; col++) {
			for (let i = 0; i < this.tableaus[col].length; i++) {
				const c = this.tableaus[col][i];
				const idx = c & IDENTITY_MASK;
				if (!isFaceUp(c) && !this.peekedCards.has(idx)) {
					candidates.push(idx);
				}
			}
		}
		if (candidates.length === 0) return;
		const pick = candidates[Math.floor(Math.random() * candidates.length)];
		this.peekedCards.add(pick);
	}

	hasWon(): boolean {
		return isWin(this.foundations);
	}

	hasMetBlind(): boolean {
		return this.score >= this.blind;
	}

	allCards(): CardByte[] {
		const out: CardByte[] = [];
		for (const c of this.stock) out.push(c);
		for (const c of this.waste) out.push(c);
		for (const f of this.foundations) for (const c of f) out.push(c);
		for (const t of this.tableaus) for (const c of t) out.push(c);
		return out;
	}

	getRank(c: CardByte): number {
		return getDisplayRank(c);
	}
}

function nowMs(): number {
	return typeof performance !== 'undefined' && performance.now
		? performance.now()
		: Date.now();
}

function blindForRound(round: number): number {
	if (round - 1 < ROUND_BLINDS.length) return ROUND_BLINDS[round - 1];
	const last = ROUND_BLINDS[ROUND_BLINDS.length - 1];
	const extra = round - ROUND_BLINDS.length;
	return Math.round(last * Math.pow(1.6, extra));
}

function loadBestRecord(): RunRecord {
	if (typeof window === 'undefined' || !window.localStorage) {
		return { ...EMPTY_RUN };
	}
	try {
		const raw = window.localStorage.getItem(STORAGE_KEY);
		if (!raw) return { ...EMPTY_RUN };
		const parsed = JSON.parse(raw) as Partial<RunRecord>;
		return {
			bestScore:
				typeof parsed.bestScore === 'number' ? parsed.bestScore : 0,
			bestRound:
				typeof parsed.bestRound === 'number' ? parsed.bestRound : 0,
			totalRuns:
				typeof parsed.totalRuns === 'number' ? parsed.totalRuns : 0,
		};
	} catch {
		return { ...EMPTY_RUN };
	}
}

function saveBestRecord(record: RunRecord) {
	if (typeof window === 'undefined' || !window.localStorage) return;
	try {
		window.localStorage.setItem(STORAGE_KEY, JSON.stringify(record));
	} catch {
	}
}
