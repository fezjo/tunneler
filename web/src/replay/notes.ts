import { inStore, NOTES } from './db.ts';

export interface Note {
  starred: boolean;
  text: string;
}

export async function loadNotes(): Promise<Map<string, Note>> {
  const result = await inStore(NOTES, 'readonly', (store) => [store.getAllKeys(), store.getAll()]);
  if (!result) return new Map();
  const [keys, notes] = result as [string[], Note[]];
  return new Map(keys.map((key, i) => [key, notes[i]]));
}

/// A note that is neither starred nor written is removed.
export async function saveNote(id: string, note: Note): Promise<void> {
  await inStore(NOTES, 'readwrite', (store) => [
    note.starred || note.text ? store.put(note, id) : store.delete(id),
  ]);
}
