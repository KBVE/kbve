import type { FieldError } from 'react-hook-form';

const fieldBase =
	'rounded-lg border border-zinc-700 bg-zinc-900/60 px-3 py-2 text-sm text-zinc-100 placeholder-zinc-500 focus:border-quest-500 focus:outline-none';

export const fieldCls = `w-full ${fieldBase}`;

export const fieldClsRow = fieldBase;

export const labelCls =
	'mb-1 block text-xs font-semibold uppercase tracking-wide text-zinc-400';

export const errBorder = (e?: unknown) => (e ? 'border-red-500' : '');

export function FieldMessage({
	error,
}: {
	error?: FieldError | { message?: string };
}) {
	if (!error?.message) return null;
	return <p className="mt-1 text-xs text-red-400">{error.message}</p>;
}
