import { setText } from '../dashboard/binder';
import { MAX_MILESTONES, termsTotalText, type TermsInput } from './contractView';

const field = (form: ParentNode, name: string) => form.querySelector<HTMLInputElement | HTMLSelectElement>(`[name="${name}"]`);
const rowsOf = (form: ParentNode) => Array.from(form.querySelectorAll<HTMLElement>('[data-ct-ms-row]'));

export function readTerms(form: ParentNode): TermsInput {
	return {
		milestones: rowsOf(form).map((r) => ({
			title: r.querySelector<HTMLInputElement>('[name="ms_title"]')?.value ?? '',
			amount: r.querySelector<HTMLInputElement>('[name="ms_amount"]')?.value ?? '',
		})),
		arbiterFee: field(form, 'arbiter_fee')?.value ?? '',
		deadline: field(form, 'deadline')?.value ?? '',
	};
}

export function addRow(form: ParentNode, title = '', amount = ''): void {
	const list = form.querySelector('[data-ct-ms-rows]');
	const tpl = form.querySelector<HTMLTemplateElement>('template[data-ct-ms-tpl]');
	if (!list || !tpl || rowsOf(form).length >= MAX_MILESTONES) return;
	const row = tpl.content.firstElementChild!.cloneNode(true) as HTMLElement;
	row.querySelector<HTMLInputElement>('[name="ms_title"]')!.value = title;
	row.querySelector<HTMLInputElement>('[name="ms_amount"]')!.value = amount;
	list.appendChild(row);
}

/** A datetime-local value in the viewer's zone. */
export function localInput(iso: string | undefined): string {
	if (!iso) return '';
	const d = new Date(iso);
	if (!Number.isFinite(d.getTime())) return '';
	const p = (n: number) => String(n).padStart(2, '0');
	return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}`;
}

export function fillTerms(
	form: ParentNode,
	currency: string,
	t: { milestones: { title: string; amount: number }[]; arbiter_fee: number; deadline?: string; arbiter_id?: string },
): void {
	for (const r of rowsOf(form)) r.remove();
	for (const m of t.milestones) addRow(form, m.title, String(m.amount));
	if (!t.milestones.length) addRow(form);
	const fee = field(form, 'arbiter_fee');
	if (fee) fee.value = String(t.arbiter_fee);
	const dl = field(form, 'deadline');
	if (dl) dl.value = localInput(t.deadline);
	const arb = field(form, 'arbiter');
	if (arb) arb.value = t.arbiter_id ?? '';
	paintTotal(form, currency);
}

export function paintTotal(form: ParentNode, currency: string): void {
	const t = readTerms(form);
	setText(form.querySelector('[data-ct-total]'), termsTotalText(t.milestones, currency, t.arbiterFee));
	const add = form.querySelector<HTMLButtonElement>('[data-ct-ms-add]');
	if (add) add.disabled = rowsOf(form).length >= MAX_MILESTONES;
	for (const b of form.querySelectorAll<HTMLButtonElement>('[data-ct-ms-remove]')) b.disabled = rowsOf(form).length <= 1;
}

/** Add and remove rows, and keep the total line current; returns the unbind. */
export function bindTerms(form: HTMLElement, currency: () => string): () => void {
	const onClick = (e: MouseEvent) => {
		const t = e.target as Element;
		if (t.closest('[data-ct-ms-add]')) {
			addRow(form);
			paintTotal(form, currency());
			return;
		}
		const rm = t.closest('[data-ct-ms-remove]');
		if (rm && rowsOf(form).length > 1) {
			rm.closest('[data-ct-ms-row]')?.remove();
			paintTotal(form, currency());
		}
	};
	const onInput = () => paintTotal(form, currency());
	form.addEventListener('click', onClick);
	form.addEventListener('input', onInput);
	form.addEventListener('change', onInput);
	if (!rowsOf(form).length) addRow(form);
	paintTotal(form, currency());
	return () => {
		form.removeEventListener('click', onClick);
		form.removeEventListener('input', onInput);
		form.removeEventListener('change', onInput);
	};
}
