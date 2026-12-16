import { IMPORTS, inStore } from './db.ts';
import { oldest } from './games.ts';

export const MAX_IMPORTS = 200;
const TIME_WIDTH = 15;

export interface StoredImport {
  path: string;
  text: string;
  createdAt: number;
  stamp: string;
}

/// Keys sort by creation time, so the oldest import is the first to go.
function keyOf(item: StoredImport): string {
  return `${String(item.createdAt).padStart(TIME_WIDTH, '0')}|${item.path}`;
}

function pathOf(key: string): string {
  return key.slice(TIME_WIDTH + 1);
}

/// The stored keys to delete before `items` go in: older copies of the same
/// paths, then the oldest others so that at most `max` imports remain.
export function keysToDrop(keys: string[], items: { path: string }[], max: number): string[] {
  const paths = new Set(items.map((item) => item.path));
  const kept = keys.filter((key) => !paths.has(pathOf(key)));
  return [
    ...keys.filter((key) => paths.has(pathOf(key))),
    ...oldest(kept, Math.max(0, max - items.length)),
  ];
}

export async function saveImports(items: StoredImport[]): Promise<void> {
  if (items.length === 0) return;
  const keys = ((await inStore(IMPORTS, 'readonly', (store) => [store.getAllKeys()]))?.[0] ??
    []) as string[];
  await inStore(IMPORTS, 'readwrite', (store) => [
    ...keysToDrop(keys, items, MAX_IMPORTS).map((key) => store.delete(key)),
    ...items.map((item) => store.put(item, keyOf(item))),
  ]);
}

export async function loadImports(): Promise<StoredImport[]> {
  const result = await inStore(IMPORTS, 'readonly', (store) => [store.getAll()]);
  return (result?.[0] ?? []) as StoredImport[];
}

export async function clearImports(): Promise<void> {
  await inStore(IMPORTS, 'readwrite', (store) => [store.clear()]);
}
