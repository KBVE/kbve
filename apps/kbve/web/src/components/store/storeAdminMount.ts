import { bindOnLoad } from '../dashboard/binder';
import { bindStoreAdmin } from './storeAdminBind';

// Dynamic-import target: the binder pulls in browser-only auth code.
bindOnLoad('[data-store-admin]', (root) => bindStoreAdmin(root));
