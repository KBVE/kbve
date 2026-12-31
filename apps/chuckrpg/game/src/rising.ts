/** The order in which the houses that have come are shown, a step a frame: the nearest first, and nothing of a house before its walls. */

type Step = () => void;
interface House {
	far: number;
	/** What is left to do until its walls stand; null until they have come. */
	walls: Step[] | null;
	up: boolean;
	/** What is on it, and what is within it, once they do. */
	on: Step[];
	within: Step[];
}

export class Rising {
	private readonly houses = new Map<number, House>();
	private readonly lost = new Set<number>();

	/** `seen` is how near a house what is within it is drawn, in metres. */
	constructor(private readonly seen: number) {}

	private of(i: number): House {
		let house = this.houses.get(i);
		if (!house) this.houses.set(i, (house = { far: Infinity, walls: null, up: false, on: [], within: [] }));
		return house;
	}

	/** Has house `i` be `far` metres off. */
	goes(i: number, far: number): void {
		this.of(i).far = far;
	}

	/** Has the walls of house `i` stand once all of `steps` are done. */
	walls(i: number, steps: Step[]): void {
		this.of(i).walls = steps;
	}

	/** Adds what waits for the walls of house `i`. */
	then(i: number, what: 'on' | 'within', step: Step): void {
		this.of(i)[what].push(step);
	}

	/** Has nobody wait for house `i`, whose walls will not come. */
	fails(i: number): void {
		this.lost.add(i);
	}

	/** Whether the walls of house `i` stand. */
	up(i: number): boolean {
		return !!this.houses.get(i)?.up;
	}

	/** Whether all within `near` metres stand, or never will. */
	whole(near: number): boolean {
		return [...this.houses].every(([i, h]) => h.up || h.far > near || this.lost.has(i));
	}

	/** Does the next step, if there is one. */
	next(): void {
		let [best, steps, least]: [House | null, Step[] | null, number] = [null, null, Infinity];
		for (const house of this.houses.values()) {
			const { far, walls, up, on, within } = house;
			const own = !up ? walls : on.length ? on : within;
			if (!own?.length) continue;
			// What is too far off to be drawn comes after all that is.
			const worth = own === within && far >= this.seen ? far + 1e6 : far;
			if (!steps || worth < least) [best, steps, least] = [house, own, worth];
		}
		if (!best || !steps) return;
		const step = steps.shift()!;
		if (steps === best.walls && !steps.length) best.up = true;
		step();
	}
}
