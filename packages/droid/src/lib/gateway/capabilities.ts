import type { BrowserCapabilities, StrategyType } from './types';

export function detectCapabilities(): BrowserCapabilities {
  if (typeof window === 'undefined') {
    return {
      hasSharedWorker: false,
      hasWorker: false,
      hasBroadcastChannel: false,
      isAndroid: false,
      isSafari: false,
    };
  }

  const userAgent = navigator.userAgent || '';

  return {
    hasSharedWorker: typeof SharedWorker !== 'undefined',
    hasWorker: typeof Worker !== 'undefined',
    hasBroadcastChannel: typeof BroadcastChannel !== 'undefined',
    isAndroid: /Android/i.test(userAgent),
    isSafari: /Safari/i.test(userAgent) && !/Chrome/i.test(userAgent),
  };
}

export function selectStrategy(capabilities?: BrowserCapabilities): StrategyType {
  const caps = capabilities || detectCapabilities();

  if (caps.hasSharedWorker && caps.hasBroadcastChannel && !caps.isAndroid) {
    return 'shared-worker';
  }

  if (caps.hasWorker && caps.hasBroadcastChannel) {
    return 'web-worker';
  }

  return 'direct';
}

export function logCapabilities(capabilities: BrowserCapabilities) {
  console.log('[SupabaseGateway] Browser capabilities:', {
    SharedWorker: capabilities.hasSharedWorker ? 'yes' : 'no',
    Worker: capabilities.hasWorker ? 'yes' : 'no',
    BroadcastChannel: capabilities.hasBroadcastChannel ? 'yes' : 'no',
    Platform: capabilities.isAndroid ? 'Android' : capabilities.isSafari ? 'Safari' : 'Desktop',
  });
}

export function getStrategyDescription(strategy: StrategyType): string {
  switch (strategy) {
    case 'shared-worker':
      return 'SharedWorker + DB Worker Pool (optimal for desktop)';
    case 'web-worker':
      return 'WebSocket Worker + DB Worker Pool (optimized for mobile)';
    case 'direct':
      return 'Direct/Main thread (compatibility fallback)';
  }
}
