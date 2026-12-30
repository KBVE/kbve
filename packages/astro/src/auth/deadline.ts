export const SIGN_OUT_DEADLINE_MS = 5_000;

/** Rejects if `work` has not settled in time; `work` itself is left running. */
export async function withDeadline<T>(
	work: Promise<T>,
	ms = SIGN_OUT_DEADLINE_MS,
): Promise<T> {
	let timer: ReturnType<typeof setTimeout> | undefined;
	try {
		return await Promise.race([
			work,
			new Promise<never>((_, reject) => {
				timer = setTimeout(
					() => reject(new Error(`no answer in ${ms}ms`)),
					ms,
				);
			}),
		]);
	} finally {
		clearTimeout(timer);
	}
}
