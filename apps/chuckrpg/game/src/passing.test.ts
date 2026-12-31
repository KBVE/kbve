import { Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { Passing } from './passing';
import { scene as shared } from './psx';

describe('the light on the hands', () => {
	const eye = new Vector3(0, 1, 0);
	const lit = () => {
		const { uAmbient, uGrade, uLampColors, uLamps } = shared;
		return { ambient: uAmbient.value.r, grade: uGrade.value.b, lamps: uLamps.value.map((l, i) => [l.x, l.y, l.z, uLampColors.value[i].x]) };
	};
	const place = (ambient: number, lamps: [x: number, much: number][]) => {
		shared.uAmbient.value.setScalar(ambient);
		shared.uLamps.value.forEach((l, i) => l.set(lamps[i]?.[0] ?? 0, 1, 0, 10));
		shared.uLampColors.value.forEach((c, i) => c.setScalar(lamps[i]?.[1] ?? 0));
	};

	it('goes from that of one place to that of the next without a jump, and leaves the place as it was', () => {
		const passing = new Passing();
		const seen = (now: number) => {
			shared.uNow.value = now;
			let on = lit();
			passing.draw(eye, () => (on = lit()));
			return on;
		};
		place(1, [[2, 3]]);
		expect(seen(5)).toEqual(lit());
		passing.begin((at) => at.add(new Vector3(100, 0, 0)), eye);
		place(0, [[1, 1], [1, 1], [101, 0.5]]);
		const next = lit();
		const about = new Vector3(100, 1, 0);
		passing.draw(about, () => {
			expect(shared.uAmbient.value.r).toBe(1);
			expect(lit().lamps).toContainEqual([102, 1, 0, 3]);
			expect(lit().lamps.slice(0, 2).map((l) => l[3])).toEqual([0, 0]);
		});
		expect(lit()).toEqual(next);
		let last = 1;
		for (let now = 5; now < 6.2; now += 1 / 60) {
			const { ambient } = seen(now);
			expect(ambient).toBeLessThanOrEqual(last);
			expect(last - ambient).toBeLessThan(0.04);
			last = ambient;
		}
		expect(seen(6.3)).toEqual(next);
	});

	it('goes on from where it had got to for someone who turns back', () => {
		const passing = new Passing();
		shared.uNow.value = 0;
		place(1, []);
		passing.begin((at) => at, eye);
		place(0, []);
		shared.uNow.value = 0.45;
		passing.begin((at) => at, eye);
		place(1, []);
		passing.draw(eye, () => expect(lit().ambient).toBeCloseTo(0.5, 6));
	});

	it('keeps that of the fires that always burn where it was, and gives it back to the place', () => {
		const passing = new Passing();
		shared.uNow.value = 0;
		place(0, []);
		shared.uHearths.value[0].set(3, 1, 0, 9.5);
		shared.uHearthCount.value = 1;
		shared.uHearthLight.value.set(2, 1, 0);
		passing.begin((at) => at, eye);
		shared.uHearthLight.value.set(0, 0, 0);
		passing.draw(eye, () => expect(lit().lamps).toContainEqual([3, 1, 0, 2]));
		shared.uHearthLight.value.set(4, 1, 0);
		shared.uNow.value = 0.45;
		passing.draw(eye, () => expect(shared.uHearthLight.value.x).toBeCloseTo(2, 6));
		expect(shared.uHearthLight.value.x).toBe(4);
	});
});
