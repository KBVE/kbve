import { VEIN } from '../claims';

/** The veins of ore that are worked out, or the plants that are picked, which are so for all who are in the valley. */
export class Lodes {
	/** For how long each that was told of stays rubble or bare, in seconds, until the game takes them. */
	private told = new Map<string, number>();

	constructor(private readonly of = VEIN) {}

	hear(lines: readonly string[]): void {
		if (lines.includes('anew')) this.told.clear();
		for (const line of lines) {
			const [, value, id] = line.split('\t');
			if (!id?.startsWith(this.of)) continue;
			this.told.set(id.slice(this.of.length), Number(value));
		}
	}

	take(): ReadonlyMap<string, number> {
		const { told } = this;
		if (told.size) this.told = new Map();
		return told;
	}
}
