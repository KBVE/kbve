import { useEffect, useId, useRef, useState, type ReactNode } from 'react';
import type { StoreId } from '@kbve/proto/wallet-schema';
import {
	StoreApiError,
	staffUpsertProduct,
	staffUpsertVariant,
	type StaffProductBody,
	type StaffVariantBody,
} from './api';
import {
	EDIT_EVENT,
	SAVED_EVENT,
	parseProduct,
	parseVariant,
	productDraft,
	variantDraft,
	type EditTarget,
	type ProductDraft,
	type Saved,
	type VariantDraft,
} from './storeAdminForm';
import { errorText } from './storeAdminView';

export interface Savers {
	product: (body: StaffProductBody) => Promise<StoreId>;
	variant: (productId: string, body: StaffVariantBody) => Promise<StoreId>;
}

const live: Savers = { product: staffUpsertProduct, variant: staffUpsertVariant };

const FULFILLMENT = [
	['digital', 'Digital'],
	['physical', 'Shipped'],
	['both', 'Shipped, with a digital copy'],
] as const;

const STATUS = [
	['active', 'Live'],
	['hidden', 'Hidden'],
	['retired', 'Retired'],
] as const;

const failText = (e: unknown) =>
	e instanceof StoreApiError
		? e.status === 404
			? 'That product no longer exists. Reload the list.'
			: errorText(e.status, e.message)
		: e instanceof Error
			? e.message
			: 'Request failed';

function Field({
	label,
	error,
	hint,
	wide,
	children,
}: {
	label: string;
	error?: string;
	hint?: string;
	wide?: boolean;
	children: (a: { id: string; 'aria-invalid'?: true; 'aria-describedby'?: string }) => ReactNode;
}) {
	const id = useId();
	const note = error ?? hint;
	return (
		<div className={wide ? 'sa-field sa-field--wide' : 'sa-field'}>
			<label htmlFor={id}>{label}</label>
			{children({
				id,
				...(error ? { 'aria-invalid': true as const } : {}),
				...(note ? { 'aria-describedby': `${id}-note` } : {}),
			})}
			{note && (
				<span id={`${id}-note`} className={error ? 'sa-field__err' : 'sa-field__hint'}>
					{note}
				</span>
			)}
		</div>
	);
}

function Shell({
	title,
	busy,
	error,
	save,
	onCancel,
	onSubmit,
	children,
}: {
	title: string;
	busy: boolean;
	error: string | null;
	save: string;
	onCancel: () => void;
	onSubmit: () => void;
	children: ReactNode;
}) {
	const ref = useRef<HTMLFormElement>(null);
	useEffect(() => {
		ref.current?.scrollIntoView?.({ block: 'nearest' });
		ref.current?.querySelector<HTMLElement>('input:not([readonly]), select, textarea')?.focus();
	}, []);
	return (
		<form
			ref={ref}
			className="bento-cell bento-card sa-editor"
			aria-label={title}
			aria-busy={busy || undefined}
			noValidate
			onSubmit={(e) => {
				e.preventDefault();
				if (!busy) onSubmit();
			}}
			onKeyDown={(e) => {
				if (e.key === 'Escape' && !busy) onCancel();
			}}>
			<h3 className="sa-editor__title">{title}</h3>
			<div className="sa-editor__grid">{children}</div>
			{error && (
				<p className="sa-editor__error" role="alert">
					{error}
				</p>
			)}
			<div className="sa-editor__acts">
				<button type="submit" className="bento-btn bento-btn--primary" disabled={busy}>
					{busy ? 'Saving…' : save}
				</button>
				<button type="button" className="bd-btn" onClick={onCancel} disabled={busy}>
					Cancel
				</button>
			</div>
		</form>
	);
}

function useSave<B>(run: (body: B) => Promise<void>) {
	const [busy, setBusy] = useState(false);
	const [error, setError] = useState<string | null>(null);
	const go = async (body: B) => {
		setBusy(true);
		setError(null);
		try {
			await run(body);
		} catch (e) {
			setError(failText(e));
			setBusy(false);
		}
	};
	return { busy, error, go };
}

function ProductForm({
	target,
	savers,
	done,
}: {
	target: Extract<EditTarget, { kind: 'product' }>;
	savers: Savers;
	done: (s: Saved | null) => void;
}) {
	const editing = target.product !== null;
	const [d, setD] = useState<ProductDraft>(() => productDraft(target.product, target.status));
	const [errors, setErrors] = useState<Partial<Record<keyof ProductDraft | 'form', string>>>({});
	const set = <K extends keyof ProductDraft>(k: K) => (v: ProductDraft[K]) => setD((x) => ({ ...x, [k]: v }));
	const save = useSave(async (body: StaffProductBody) => {
		const { id } = await savers.product(body);
		done({ kind: 'product', id, body });
	});
	return (
		<Shell
			title={editing ? `Edit ${target.product!.title}` : 'New product'}
			save="Save product"
			busy={save.busy}
			error={save.error ?? errors.form ?? null}
			onCancel={() => done(null)}
			onSubmit={() => {
				const r = parseProduct(d, editing ? [] : target.taken);
				setErrors(r.ok ? {} : r.errors);
				if (r.ok) void save.go(r.body);
			}}>
			<Field label="Title" error={errors.title}>
				{(a) => <input {...a} value={d.title} maxLength={128} autoComplete="off" onChange={(e) => set('title')(e.target.value)} />}
			</Field>
			<Field
				label="Slug"
				error={errors.slug}
				hint={editing ? 'Fixed once created.' : 'The product’s id in links and purchases. Fixed once created.'}>
				{(a) => (
					<input
						{...a}
						value={d.slug}
						readOnly={editing}
						autoComplete="off"
						spellCheck={false}
						onChange={(e) => set('slug')(e.target.value.toLowerCase())}
					/>
				)}
			</Field>
			<Field label="Price (credits)" error={errors.price}>
				{(a) => <input {...a} value={d.price} inputMode="numeric" autoComplete="off" onChange={(e) => set('price')(e.target.value)} />}
			</Field>
			<Field label="Delivery" error={errors.fulfillment}>
				{(a) => (
					<select {...a} value={d.fulfillment} onChange={(e) => set('fulfillment')(e.target.value as ProductDraft['fulfillment'])}>
						{FULFILLMENT.map(([v, l]) => (
							<option key={v} value={v}>
								{l}
							</option>
						))}
					</select>
				)}
			</Field>
			<Field label="Status" error={errors.status}>
				{(a) => (
					<select {...a} value={d.status} onChange={(e) => set('status')(e.target.value as ProductDraft['status'])}>
						{STATUS.map(([v, l]) => (
							<option key={v} value={v}>
								{l}
							</option>
						))}
					</select>
				)}
			</Field>
			<Field label="Description" error={errors.description} wide>
				{(a) => <textarea {...a} rows={3} value={d.description} onChange={(e) => set('description')(e.target.value)} />}
			</Field>
			<Field label="Asset reference (JSON)" error={errors.asset_ref} hint="Public: anyone can read it from the catalog." wide>
				{(a) => (
					<textarea
						{...a}
						rows={2}
						spellCheck={false}
						className="sa-mono"
						placeholder="{}"
						value={d.asset_ref}
						onChange={(e) => set('asset_ref')(e.target.value)}
					/>
				)}
			</Field>
		</Shell>
	);
}

function VariantForm({
	target,
	savers,
	done,
}: {
	target: Extract<EditTarget, { kind: 'variant' }>;
	savers: Savers;
	done: (s: Saved | null) => void;
}) {
	const { product, variant } = target;
	const [d, setD] = useState<VariantDraft>(() => variantDraft(product, variant, target.status));
	const [errors, setErrors] = useState<Partial<Record<keyof VariantDraft | 'form', string>>>({});
	const set = <K extends keyof VariantDraft>(k: K) => (v: VariantDraft[K]) => setD((x) => ({ ...x, [k]: v }));
	const save = useSave(async (body: StaffVariantBody) => {
		const { id } = await savers.variant(product.product_id, body);
		done({ kind: 'variant', id, product_id: product.product_id, body });
	});
	return (
		<Shell
			title={variant ? `Edit ${variant.sku} of ${product.title}` : `New variant of ${product.title}`}
			save="Save variant"
			busy={save.busy}
			error={save.error ?? errors.form ?? null}
			onCancel={() => done(null)}
			onSubmit={() => {
				const r = parseVariant(d, variant, target.taken);
				setErrors(r.ok ? {} : r.errors);
				if (r.ok) void save.go(r.body);
			}}>
			<Field label="SKU" error={errors.sku} hint={variant ? 'Fixed once created.' : 'Unique across the whole store.'}>
				{(a) => (
					<input
						{...a}
						value={d.sku}
						readOnly={!!variant}
						autoComplete="off"
						spellCheck={false}
						onChange={(e) => set('sku')(e.target.value)}
					/>
				)}
			</Field>
			<Field label="Price (credits)" error={errors.price}>
				{(a) => <input {...a} value={d.price} inputMode="numeric" autoComplete="off" onChange={(e) => set('price')(e.target.value)} />}
			</Field>
			<Field
				label="Stock"
				error={errors.stock}
				hint={variant ? (variant.stock === null ? 'Unlimited, and stays so.' : 'Counted, and stays so.') : 'Blank for unlimited.'}>
				{(a) => <input {...a} value={d.stock} inputMode="numeric" autoComplete="off" onChange={(e) => set('stock')(e.target.value)} />}
			</Field>
			<Field label="Status" error={errors.status}>
				{(a) => (
					<select {...a} value={d.status} onChange={(e) => set('status')(e.target.value as VariantDraft['status'])}>
						{STATUS.map(([v, l]) => (
							<option key={v} value={v}>
								{l}
							</option>
						))}
					</select>
				)}
			</Field>
			<Field label="Attributes (JSON)" error={errors.attributes} wide>
				{(a) => (
					<textarea
						{...a}
						rows={2}
						spellCheck={false}
						className="sa-mono"
						placeholder='{"size":"L"}'
						value={d.attributes}
						onChange={(e) => set('attributes')(e.target.value)}
					/>
				)}
			</Field>
		</Shell>
	);
}

const keyOf = (t: EditTarget) =>
	t.kind === 'product' ? `p:${t.product?.product_id ?? 'new'}` : `v:${t.product.product_id}:${t.variant?.variant_id ?? 'new'}`;

/** Opened by the store admin binder's row buttons; tells it what was saved. */
export default function ReactStoreAdminEditor({ savers = live }: { savers?: Savers }) {
	const [target, setTarget] = useState<EditTarget | null>(null);
	const [seq, setSeq] = useState(0);
	const anchor = useRef<HTMLSpanElement>(null);

	useEffect(() => {
		const open = (e: Event) => {
			setTarget((e as CustomEvent<EditTarget>).detail);
			setSeq((n) => n + 1);
		};
		document.addEventListener(EDIT_EVENT, open);
		return () => document.removeEventListener(EDIT_EVENT, open);
	}, []);

	const done = (s: Saved | null) => {
		if (s) anchor.current?.dispatchEvent(new CustomEvent<Saved>(SAVED_EVENT, { detail: s, bubbles: true }));
		setTarget(null);
	};

	return (
		<>
			<span ref={anchor} hidden />
			{target?.kind === 'product' && <ProductForm key={`${keyOf(target)}:${seq}`} target={target} savers={savers} done={done} />}
			{target?.kind === 'variant' && <VariantForm key={`${keyOf(target)}:${seq}`} target={target} savers={savers} done={done} />}
		</>
	);
}
