import type { GridContents, GridPlacement } from './rows';

/** Cells across and down. */
export type Size = [w: number, h: number];
export type Laid = Required<GridPlacement>;
export interface Grid extends GridContents {
	placed: Laid[];
}
type SizeOf = (ref: string) => Size;

export const turn = ([w, h]: Size, turned: boolean): Size => (turned ? [h, w] : [w, h]);

/** What lies on any of these cells. */
export function under(grid: Grid, size: SizeOf, x: number, y: number, [w, h]: Size): Laid[] {
	return grid.placed.filter((p) => {
		const [pw, ph] = turn(size(p.item.item_ref), p.turned);
		return p.x < x + w && x < p.x + pw && p.y < y + h && y < p.y + ph;
	});
}

/** Where a thing first fits, as Diablo fills a bag: down each column from the left, upright before turned. */
export function room(grid: Grid, size: SizeOf, ref: string): Pick<Laid, 'x' | 'y' | 'turned'> | null {
	for (const turned of [false, true]) {
		const [w, h] = turn(size(ref), turned);
		for (let x = 0; x + w <= grid.width; x++) for (let y = 0; y + h <= grid.height; y++) if (!under(grid, size, x, y, [w, h]).length) return { x, y, turned };
	}
	return null;
}

/** The top-left cell of a thing held by its middle at `x`, `y`, kept inside the grid. */
export function corner(grid: Grid, x: number, y: number, [w, h]: Size): [number, number] {
	return [Math.max(0, Math.min(grid.width - w, Math.round(x - w / 2))), Math.max(0, Math.min(grid.height - h, Math.round(y - h / 2)))];
}

/** Lays everything out again, largest first. Leaves it as it was if that would not all fit. */
export function tidy(grid: Grid, size: SizeOf): void {
	const area = (p: Laid) => size(p.item.item_ref)[0] * size(p.item.item_ref)[1];
	const neat: Grid = { ...grid, placed: [] };
	for (const p of [...grid.placed].sort((a, b) => area(b) - area(a) || a.item.item_ref.localeCompare(b.item.item_ref) || b.item.count - a.item.count)) {
		const at = room(neat, size, p.item.item_ref);
		if (!at) return;
		neat.placed.push({ item: p.item, ...at });
	}
	grid.placed = neat.placed;
}
