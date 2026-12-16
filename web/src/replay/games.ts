import { GAMES, inStore } from './db.ts';

const MAX_GAMES = 100;

interface StoredGame {
  name: string;
  text: string;
}

/// Game names start with their creation time, so sorting them puts the oldest
/// first.
export function oldest(names: string[], keep: number): string[] {
  return [...names].sort().slice(0, Math.max(0, names.length - keep));
}

export async function saveGame(name: string, text: string): Promise<boolean> {
  const put = await inStore(GAMES, 'readwrite', (store) => [store.put(text, name)]);
  if (!put) return false;
  const keys = await inStore(GAMES, 'readonly', (store) => [store.getAllKeys()]);
  const surplus = oldest((keys?.[0] ?? []) as string[], MAX_GAMES);
  if (surplus.length > 0) await deleteGames(surplus);
  return true;
}

export async function loadGames(): Promise<StoredGame[]> {
  const result = await inStore(GAMES, 'readonly', (store) => [store.getAllKeys(), store.getAll()]);
  if (!result) return [];
  const [keys, texts] = result as [string[], string[]];
  return keys.map((name, i) => ({ name, text: texts[i] }));
}

export async function deleteGames(names: string[]): Promise<void> {
  await inStore(GAMES, 'readwrite', (store) => names.map((name) => store.delete(name)));
}

export async function clearGames(): Promise<void> {
  await inStore(GAMES, 'readwrite', (store) => [store.clear()]);
}
