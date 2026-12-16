import { notify } from './ui/notify.ts';

const HINT = import.meta.env?.VITE_PROBOJ_UI === '1' ? '. Run python3 update.py' : '';

export function isNewer(latest: string, current: string): boolean {
  const a = (latest.match(/\d+/g) ?? []).map(Number);
  const b = (current.match(/\d+/g) ?? []).map(Number);
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const diff = (a[i] ?? 0) - (b[i] ?? 0);
    if (diff !== 0) return diff > 0;
  }
  return false;
}

export async function checkForUpdate(): Promise<void> {
  if (typeof __UPDATE_URL__ === 'undefined' || !__UPDATE_URL__) return;
  try {
    const res = await fetch(__UPDATE_URL__, { cache: 'no-store' });
    const { version } = await res.json();
    if (typeof version === 'string' && isNewer(version, __VERSION__)) {
      notify(`Version ${version} is available (this is ${__VERSION__})${HINT}`, 'neutral');
    }
  } catch {
    // Offline or unreachable: nothing to report.
  }
}
