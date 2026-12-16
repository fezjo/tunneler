import { FOLDERS, inStore } from './db.ts';

const KEY = 'folder';

export async function loadFolder(): Promise<FileSystemDirectoryHandle | null> {
  const result = await inStore(FOLDERS, 'readonly', (store) => [store.get(KEY)]);
  return (result?.[0] as FileSystemDirectoryHandle | undefined) ?? null;
}

export async function saveFolder(handle: FileSystemDirectoryHandle): Promise<void> {
  await inStore(FOLDERS, 'readwrite', (store) => [store.put(handle, KEY)]);
}

export async function forgetFolder(): Promise<void> {
  await inStore(FOLDERS, 'readwrite', (store) => [store.delete(KEY)]);
}
