import { useState, useEffect } from 'react';
import * as api from '../api';

/**
 * Returns true on Android and iOS. Defaults to false until the platform query
 * resolves (typically <10ms, before the first render cycle completes).
 */
export function usePlatform(): boolean {
  const [isMobile, setIsMobile] = useState(false);
  useEffect(() => {
    try {
      const p = api.getPlatform();
      setIsMobile(p === 'android' || p === 'ios');
    } catch {
      /* desktop fallback: remain false */
    }
  }, []);
  return isMobile;
}
