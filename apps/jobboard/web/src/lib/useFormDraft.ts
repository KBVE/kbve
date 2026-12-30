import { useEffect, useRef } from 'react';
import type { FieldValues, UseFormReset, UseFormWatch } from 'react-hook-form';
import { jobboardStore } from './persister';

// Keeps a react-hook-form's values in droid storage so a half-filled form
// refills after a reload; clearDraft() drops it after a successful submit.

interface FormDraftOptions<T extends FieldValues> {
	key: string;
	watch: UseFormWatch<T>;
	reset: UseFormReset<T>;
	defaults: T;
	enabled?: boolean;
	debounceMs?: number;
}

export function useFormDraft<T extends FieldValues>({
	key,
	watch,
	reset,
	defaults,
	enabled = true,
	debounceMs = 400,
}: FormDraftOptions<T>): { clearDraft: () => void } {
	const cleared = useRef(false);
	const edited = useRef(false);
	const draftKey = `draft:${key}`;

	useEffect(() => {
		if (!enabled) return;
		let active = true;
		void jobboardStore.get<Partial<T>>(draftKey).then((saved) => {
			// Droid can boot after the user starts typing; their input wins.
			if (active && saved && !cleared.current && !edited.current) {
				reset({ ...defaults, ...saved });
			}
		});
		return () => {
			active = false;
		};
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [draftKey, enabled]);

	useEffect(() => {
		if (!enabled) return;
		let timer: ReturnType<typeof setTimeout> | undefined;
		const sub = watch((values) => {
			if (cleared.current) return;
			edited.current = true;
			clearTimeout(timer);
			timer = setTimeout(() => {
				void jobboardStore.set(draftKey, values);
			}, debounceMs);
		});
		return () => {
			clearTimeout(timer);
			sub.unsubscribe();
		};
		// eslint-disable-next-line react-hooks/exhaustive-deps
	}, [draftKey, enabled, debounceMs]);

	const clearDraft = () => {
		cleared.current = true;
		void jobboardStore.remove(draftKey);
	};

	return { clearDraft };
}
