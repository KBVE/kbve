import { bindOnLoad } from './binder';
import { bindAccount } from './accountBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-account]', (root) => bindAccount(root));
