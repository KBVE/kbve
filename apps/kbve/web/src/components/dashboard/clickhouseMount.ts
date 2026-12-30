import { bindOnLoad } from './binder';
import { bindClickHouse } from './clickhouseBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-ch]', (root) => bindClickHouse(root));
