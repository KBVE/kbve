/** What is made once for all that look alike, and let go of once nothing has looked so for a while: of those that nothing has, the last `spares` are kept. */
export class Spares<T> {
	private readonly all = new Map<string, { one: T; uses: number }>();

	constructor(
		private readonly spares: number,
		private readonly frees: (one: T, name: string) => void,
	) {}

	/** One more has it, until it `leaves`. */
	takes(name: string, makes: () => T): T {
		let had = this.all.get(name);
		if (!had) this.all.set(name, (had = { one: makes(), uses: 0 }));
		had.uses++;
		return had.one;
	}

	leaves(name: string): void {
		const had = this.all.get(name);
		if (!had || --had.uses) return;
		this.all.delete(name);
		this.all.set(name, had);
		const idle = [...this.all].filter(([, { uses }]) => !uses);
		for (const [old, { one }] of idle.slice(0, Math.max(0, idle.length - this.spares))) {
			this.all.delete(old);
			this.frees(one, old);
		}
	}
}
