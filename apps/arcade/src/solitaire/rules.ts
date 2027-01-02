import {
	type CardByte,
	getColor,
	getDisplayRank,
	getSuit,
	isFaceUp,
	isJoker,
	isMonster,
} from './cards';

export function canDropOnTableau(moving: CardByte, column: number[]): boolean {
	if (isMonster(moving)) return false;
	if (isJoker(moving)) return true;
	if (column.length === 0) return getDisplayRank(moving) === 13;

	const top = column[column.length - 1];
	if (!isFaceUp(top)) return false;
	if (isMonster(top)) return false;
	if (isJoker(top)) return true;

	const colorOk = getColor(moving) !== getColor(top);
	const rankOk = getDisplayRank(moving) === getDisplayRank(top) - 1;
	return colorOk && rankOk;
}

export function canDropOnFoundation(
	moving: CardByte,
	foundation: number[],
): boolean {
	if (isJoker(moving) || isMonster(moving)) return false;
	if (foundation.length === 13) return false;
	const expectedRank = foundation.length + 1;
	return getDisplayRank(moving) === expectedRank;
}

export function movableRun(
	column: number[],
	fromIndex: number,
): number[] | null {
	const len = column.length;
	if (fromIndex < 0 || fromIndex >= len) return null;
	for (let i = fromIndex; i < len; i++) {
		const c = column[i];
		if (!isFaceUp(c)) return null;
		if (isMonster(c)) return null;
		if (i === fromIndex) continue;
		const prev = column[i - 1];
		if (isJoker(c) || isJoker(prev)) continue;
		const colorOk = getColor(c) !== getColor(prev);
		const rankOk = getDisplayRank(c) === getDisplayRank(prev) - 1;
		if (!(colorOk && rankOk)) return null;
	}
	const out: number[] = new Array(len - fromIndex);
	for (let i = fromIndex; i < len; i++) out[i - fromIndex] = column[i];
	return out;
}

export function isMovableRun(column: number[], fromIndex: number): boolean {
	const len = column.length;
	if (fromIndex < 0 || fromIndex >= len) return false;
	for (let i = fromIndex; i < len; i++) {
		const c = column[i];
		if (!isFaceUp(c)) return false;
		if (isMonster(c)) return false;
		if (i === fromIndex) continue;
		const prev = column[i - 1];
		if (isJoker(c) || isJoker(prev)) continue;
		const colorOk = getColor(c) !== getColor(prev);
		const rankOk = getDisplayRank(c) === getDisplayRank(prev) - 1;
		if (!(colorOk && rankOk)) return false;
	}
	return true;
}

export function isWin(foundations: number[][]): boolean {
	if (foundations.length !== 4) return false;
	for (let i = 0; i < 4; i++) {
		if (foundations[i].length !== 13) return false;
	}
	return true;
}

export { isJoker, getSuit };
