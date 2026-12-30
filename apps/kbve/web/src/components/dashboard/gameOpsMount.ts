import { bindOnLoad } from './binder';
import { bindGameOps } from './gameOps';

// Dynamic-import target: homeService pulls in browser-only auth code.
bindOnLoad('[data-gameops]', (root) => bindGameOps(root));
