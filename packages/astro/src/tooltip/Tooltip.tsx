import {
	cloneElement,
	useEffect,
	useRef,
	useState,
	type ReactElement,
	type ReactNode,
	type Ref,
} from 'react';
import { createPortal } from 'react-dom';
import { useStore } from '@nanostores/react';
import { $activeTooltip } from '@kbve/droid/state/tooltip';
import {
	bindTips,
	hideTip,
	positionTip,
	repositionTip,
	showTip,
	tipBody,
	type BindOptions,
	type Side,
	type Target,
} from './tip';

export interface TooltipProps {
	content: ReactNode;
	side?: Side;
	delay?: number;
	disabled?: boolean;
	children: ReactElement<Record<string, unknown> & { ref?: Ref<HTMLElement> }>;
}

export function Tooltip({
	content,
	side = 'top',
	delay = 150,
	disabled = false,
	children,
}: TooltipProps) {
	const trigger = useRef<HTMLElement | null>(null);
	const timer = useRef(0);
	const [id, setId] = useState<string | null>(null);
	const active = useStore($activeTooltip);
	const shown = id !== null && active === id;

	const open = () => {
		if (disabled) return;
		window.clearTimeout(timer.current);
		timer.current = window.setTimeout(() => {
			if (!trigger.current) return;
			setId(showTip(trigger.current, null, side));
		}, delay);
	};
	const close = () => {
		window.clearTimeout(timer.current);
		if (id) hideTip(id);
		setId(null);
	};

	useEffect(() => {
		if (shown && trigger.current) positionTip(trigger.current, side);
	}, [shown, content, side]);

	useEffect(() => () => window.clearTimeout(timer.current), []);

	const own = (children as ReactElement<{ ref?: Ref<HTMLElement> }>).props.ref;
	const child = cloneElement(children, {
		ref: (node: HTMLElement | null) => {
			trigger.current = node;
			if (typeof own === 'function') own(node);
			else if (own && typeof own === 'object')
				(own as { current: HTMLElement | null }).current = node;
		},
		'aria-describedby': shown ? 'kb-tip' : undefined,
		onPointerEnter: open,
		onPointerLeave: close,
		onFocus: open,
		onBlur: close,
	});

	return (
		<>
			{child}
			{shown && createPortal(content, tipBody())}
		</>
	);
}

export interface TipCardsProps {
	selector: string;
	root?: string;
	className?: string;
	side?: Side;
	follow?: BindOptions['follow'];
	children: (target: HTMLElement) => ReactNode;
}

export function TipCards({
	selector,
	root,
	className,
	side = 'bottom',
	follow = 'pointer',
	children,
}: TipCardsProps) {
	const [target, setTarget] = useState<HTMLElement | null>(null);

	useEffect(() => {
		const host =
			(root && document.querySelector<HTMLElement>(root)) || document;
		return bindTips(
			host,
			{ follow, side, className, content: () => null, onTarget: setTarget },
			selector,
		);
	}, [selector, root, className, side, follow]);

	useEffect(() => {
		if (target) repositionTip();
	});

	return target ? createPortal(children(target), tipBody()) : null;
}

export function useTipAt(
	at: Target | null,
	side: Side = 'right',
	className?: string,
): HTMLElement | null {
	const id = useRef('');
	const active = useStore($activeTooltip);

	useEffect(() => {
		if (!at) {
			if (id.current) hideTip(id.current);
			id.current = '';
			return;
		}
		if (id.current && $activeTooltip.get() === id.current)
			positionTip(at, side);
		else id.current = showTip(at, null, side, className);
	}, [at, side, className]);

	useEffect(
		() => () => {
			if (id.current) hideTip(id.current);
		},
		[],
	);

	const shown = id.current !== '' && active === id.current;
	useEffect(() => {
		if (shown) repositionTip();
	});
	return shown ? tipBody() : null;
}
