const DB_NAME = 'tunneler-replays';
export const FOLDERS = 'folders';
export const GAMES = 'games';
export const IMPORTS = 'imports';
export const NOTES = 'notes';

function openDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') return Promise.resolve(null);
  return new Promise((resolve) => {
    const request = indexedDB.open(DB_NAME, 5);
    request.onupgradeneeded = () => {
      for (const name of [FOLDERS, GAMES, IMPORTS, NOTES]) {
        if (!request.result.objectStoreNames.contains(name)) request.result.createObjectStore(name);
      }
    };
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => resolve(null);
    request.onblocked = () => resolve(null);
  });
}

/// Runs `work` on one store and resolves with its result once the transaction
/// commits; null when storage is unavailable or the transaction fails.
export async function inStore(
  store: string,
  mode: IDBTransactionMode,
  work: (store: IDBObjectStore) => IDBRequest[],
): Promise<unknown[] | null> {
  const db = await openDb();
  if (!db) return null;
  return new Promise((resolve) => {
    const done = (value: unknown[] | null): void => {
      db.close();
      resolve(value);
    };
    try {
      const tx = db.transaction(store, mode);
      const requests = work(tx.objectStore(store));
      tx.oncomplete = () => done(requests.map((request) => request.result));
      tx.onabort = () => done(null);
    } catch {
      done(null);
    }
  });
}
