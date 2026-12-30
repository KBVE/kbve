// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import '@testing-library/jest-dom/vitest';
import ReactStoreAdminEditor, { type Savers } from './ReactStoreAdminEditor';
import { StoreApiError, type StoreProduct } from './api';
import { EDIT_EVENT, SAVED_EVENT, type EditTarget, type Saved } from './storeAdminForm';

const PRODUCT: StoreProduct = {
	product_id: 'p1',
	slug: 'hoodie',
	title: 'Hoodie',
	description: null,
	price: 900,
	currency: 'credits',
	fulfillment: 'physical',
	asset_ref: {},
	variant_count: 0,
	created_at: '2026-10-01T00:00:00Z',
};

function mount(savers: Partial<Savers> = {}) {
	const s: Savers = {
		product: vi.fn(async () => ({ id: 'p-new' })),
		variant: vi.fn(async () => ({ id: 'v-new' })),
		...savers,
	};
	const saved: Saved[] = [];
	document.addEventListener(SAVED_EVENT, (e) => saved.push((e as CustomEvent<Saved>).detail));
	render(<ReactStoreAdminEditor savers={s} />);
	const open = (t: EditTarget) => act(() => void document.dispatchEvent(new CustomEvent(EDIT_EVENT, { detail: t })));
	return { s, saved, open };
}

const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });

describe('ReactStoreAdminEditor', () => {
	it('renders nothing until a row asks for it', () => {
		mount();
		expect(screen.queryByRole('form')).toBeNull();
	});

	it('creates a product and reports it', async () => {
		const { s, saved, open } = mount();
		open({ kind: 'product', product: null, status: 'active' });
		type('Title', 'Mug');
		type('Slug', 'Mug');
		type('Price (credits)', '50');
		await act(async () => void fireEvent.click(screen.getByRole('button', { name: 'Save product' })));
		const body = { slug: 'mug', title: 'Mug', description: null, price: 50, fulfillment: 'digital', asset_ref: {}, status: 'active' };
		expect(s.product).toHaveBeenCalledWith(body);
		expect(saved).toContainEqual({ kind: 'product', id: 'p-new', body });
		expect(screen.queryByRole('form')).toBeNull();
	});

	it('shows field errors and does not call the store', async () => {
		const { s, open } = mount();
		open({ kind: 'product', product: null, status: 'active' });
		await act(async () => void fireEvent.click(screen.getByRole('button', { name: 'Save product' })));
		expect(s.product).not.toHaveBeenCalled();
		expect(screen.getByLabelText('Slug')).toHaveAttribute('aria-invalid', 'true');
		expect(screen.getByLabelText('Title')).toHaveAttribute('aria-invalid', 'true');
	});

	it('edits a product with its slug fixed', () => {
		const { open } = mount();
		open({ kind: 'product', product: PRODUCT, status: 'hidden' });
		expect(screen.getByRole('form', { name: 'Edit Hoodie' })).toBeInTheDocument();
		expect(screen.getByLabelText('Slug')).toHaveAttribute('readonly');
		expect(screen.getByLabelText('Status')).toHaveValue('hidden');
	});

	it('saves a variant against its product and keeps the form on a refusal', async () => {
		const { s, open } = mount({
			variant: vi.fn(async () => {
				throw new StoreApiError('sku HAT already belongs to another product', 409);
			}),
		});
		open({ kind: 'variant', product: PRODUCT, variant: null, status: 'active' });
		type('SKU', 'HAT');
		type('Stock', '3');
		await act(async () => void fireEvent.click(screen.getByRole('button', { name: 'Save variant' })));
		expect(s.variant).toHaveBeenCalledWith('p1', { sku: 'HAT', attributes: {}, price: 900, stock: 3, status: 'active' });
		expect(screen.getByRole('alert')).toHaveTextContent('already belongs to another product');
		expect(screen.getByRole('form', { name: 'New variant of Hoodie' })).toBeInTheDocument();
	});
});
