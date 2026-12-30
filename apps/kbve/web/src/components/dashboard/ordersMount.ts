import { bindOnLoad } from './binder';
import { bindOrders } from './ordersBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-orders]', (root) => bindOrders(root));
