import { BinaryReader } from '@bufbuild/protobuf/wire';
import { clearGames, deleteGames, loadGames, saveGame } from './games.ts';
import {
  clearImports as clearStored,
  loadImports,
  MAX_IMPORTS,
  saveImports,
  type StoredImport,
} from './imports.ts';
import { PlanTrack } from './plans.ts';
import { SayTrack } from './says.ts';
import type { Keyframe, RoundLog } from './replay';

interface KillMark {
  tick: number;
  killer: number;
  victim: number;
  mine: boolean;
}

type RecordSource = 'local' | 'imported';

export interface RoundRecord {
  id: string;
  gameId: string;
  round: number;
  createdAt: number;
  config: Uint8Array;
  names: string[];
  colors: number[];
  teams: number[];
  tanks: number;
  startTick: number;
  endTick: number;
  inputs: Uint8Array;
  keyframes: Keyframe[];
  kills: KillMark[];
  plans: PlanTrack | null;
  says: SayTrack | null;
  setup: string | null;
  direct: boolean;
  directMask: number;
  source: RecordSource;
}

export interface RecordingFile {
  file: File;
  path: string;
}

interface ImportResult {
  records: number;
  files: number;
}

const RECORDING = /\.tun$/i;

function isRecording(path: string): boolean {
  const name = path.slice(path.lastIndexOf('/') + 1).toLowerCase();
  return RECORDING.test(name) || name === 'observer.gz';
}

function fileTime(path: string, modified: number): number {
  const match = /^match-(\d+)-/.exec(path.slice(path.lastIndexOf('/') + 1));
  return match ? Number(match[1]) : modified;
}

function bytes(base64: string): Uint8Array {
  const text = atob(base64);
  const out = new Uint8Array(text.length);
  for (let i = 0; i < text.length; i++) out[i] = text.charCodeAt(i);
  return out;
}

function base64(bytes: Uint8Array): string {
  let text = '';
  for (let at = 0; at < bytes.length; at += 0x8000) {
    text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  }
  return btoa(text);
}

function roster(config: Uint8Array): { colors: number[]; teams: number[] } {
  const reader = new BinaryReader(config);
  const colors: number[] = [];
  const teams: number[] = [];
  while (reader.pos < config.length) {
    const tag = reader.uint32();
    const into = (tag >>> 3) === 3 ? teams : (tag >>> 3) === 4 ? colors : null;
    if (!into) {
      reader.skip(tag & 7);
      continue;
    }
    if ((tag & 7) === 2) {
      const end = reader.uint32() + reader.pos;
      while (reader.pos < end) into.push(reader.uint32());
    } else {
      into.push(reader.uint32());
    }
  }
  return { colors, teams };
}

function kills(fields: Map<string, string>): KillMark[] {
  const words = (fields.get('KILLS') ?? '').split(/\s+/).filter(Boolean).map(Number);
  const count = words[0] ?? 0;
  const marks: KillMark[] = [];
  for (let i = 0; i < count; i++) {
    const at = 1 + i * 4;
    if (at + 3 >= words.length) break;
    marks.push({
      tick: words[at],
      killer: words[at + 1],
      victim: words[at + 2],
      mine: words[at + 3] !== 0,
    });
  }
  return marks;
}

function decoded<T>(
  fields: Map<string, string>,
  key: string,
  decode: (bytes: Uint8Array) => T,
): T | null {
  const text = fields.get(key);
  if (!text) return null;
  try {
    return decode(bytes(text));
  } catch {
    return null;
  }
}

function fromBlock(
  fields: Map<string, string>,
  names: string[],
  file: string,
  index: number,
  createdAt: number,
  source: RecordSource,
): RoundRecord | null {
  const tanks = Number(fields.get('TANKS') ?? 0);
  const round = Number(fields.get('ROUND') ?? index);
  const startTick = Number(fields.get('START') ?? 0);
  const ticks = Number(fields.get('TICKS') ?? 0);
  const config = bytes(fields.get('CONFIG') ?? '');
  const state = bytes(fields.get('STATE') ?? '');
  const inputs = bytes(fields.get('INPUTS') ?? '');
  if (
    !Number.isInteger(tanks) ||
    tanks <= 0 ||
    !Number.isInteger(round) ||
    round < 0 ||
    !Number.isInteger(startTick) ||
    !Number.isInteger(ticks) ||
    ticks < 0 ||
    config.length === 0 ||
    state.length === 0 ||
    inputs.length !== ticks * tanks
  ) {
    return null;
  }
  let colors: number[];
  let teams: number[];
  try {
    ({ colors, teams } = roster(config));
  } catch {
    return null;
  }
  return {
    id: `${file}:${index}`,
    gameId: file,
    round,
    createdAt,
    config,
    names: Array.from({ length: tanks }, (_, slot) => names[slot] ?? ''),
    colors,
    teams,
    tanks,
    startTick,
    endTick: startTick + ticks,
    inputs,
    keyframes: [{ tick: startTick, state, inputStart: 0, sync: false }],
    kills: kills(fields),
    plans: decoded(fields, 'PLANS', PlanTrack.decode),
    says: decoded(fields, 'SAYS', SayTrack.decode),
    setup: fields.get('SETUP') ?? null,
    direct: fields.get('INPUT_MODE') !== 'filter',
    directMask:
      fields.get('INPUT_MODE') === 'filter'
        ? Number(fields.get('DIRECT') ?? 0)
        : (1 << tanks) - 1,
    source,
  };
}

export function parseRecording(
  text: string,
  file: string,
  createdAt = Date.now(),
  source: RecordSource = 'imported',
  offset = 0,
): RoundRecord[] {
  const records: RoundRecord[] = [];
  let fields: Map<string, string> | null = null;
  let names: string[] = [];
  const finish = (): void => {
    if (!fields) return;
    const record = fromBlock(fields, names, file, offset + records.length, createdAt, source);
    if (record) records.push(record);
    fields = null;
  };
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (line === '.') {
      finish();
      continue;
    }
    if (line === 'OBSERVE 1') {
      fields = new Map();
      names = [];
      continue;
    }
    if (!fields) continue;
    const at = line.indexOf(' ');
    const key = at < 0 ? line : line.slice(0, at);
    const value = at < 0 ? '' : line.slice(at + 1);
    if (key === 'NAMES') {
      const words = value.split(/\s+/).filter(Boolean);
      names = words.slice(1, 1 + Number(words[0]));
    } else if (key === 'NAME') {
      names.push(value);
    } else {
      fields.set(key, value);
    }
  }
  finish();
  return records;
}

function block(log: RoundLog, names: string[]): string {
  const ticks = Math.floor(log.inputs.length / log.tanks);
  const inputs = Uint8Array.from(log.inputs.slice(0, ticks * log.tanks));
  const lines = [
    'OBSERVE 1',
    'INPUT_MODE filter',
    ...(log.directMask !== 0 ? [`DIRECT ${log.directMask}`] : []),
    `ROUND ${log.round}`,
    `TANKS ${log.tanks}`,
    `START ${log.keyTick}`,
    `TICKS ${ticks}`,
    `CONFIG ${base64(log.config)}`,
    `STATE ${base64(log.keyState)}`,
    `NAMES ${names.length}`,
    ...names.map((name) => `NAME ${name}`),
  ];
  if (log.kills.length > 0) {
    const marks = log.kills.map(
      (kill) => `${kill.tick} ${kill.killer} ${kill.victim} ${kill.mine ? 1 : 0}`,
    );
    lines.push(`KILLS ${log.kills.length} ${marks.join(' ')}`);
  }
  lines.push(`INPUTS ${base64(inputs)}`, '.', '');
  return lines.join('\n');
}

async function readRecording(file: File): Promise<string> {
  if (file.name.toLowerCase() !== 'observer.gz') return file.text();
  const stream = file.stream().pipeThrough(new DecompressionStream('gzip'));
  return new Response(stream).text();
}

export async function collectRecordings(
  dir: FileSystemDirectoryHandle,
  prefix = '',
): Promise<RecordingFile[]> {
  const out: RecordingFile[] = [];
  for await (const [name, entry] of dir.entries()) {
    const path = prefix ? `${prefix}/${name}` : name;
    if (entry.kind === 'file') {
      if (isRecording(path)) {
        out.push({ file: await (entry as FileSystemFileHandle).getFile(), path });
      }
    } else {
      out.push(...(await collectRecordings(entry as FileSystemDirectoryHandle, path)));
    }
  }
  return out;
}

function newGameId(): string {
  return crypto.randomUUID?.() ?? `${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

export class HistoryStore {
  onError: ((message: string) => void) | null = null;
  private file = '';
  private text = '';
  private createdAt = 0;
  private names: string[] = [];
  private stored = new Map<string, RoundRecord[]>();
  private loaded: Promise<void> | null = null;
  private imported = new Map<string, RoundRecord>();
  private stamps = new Map<string, string>();

  begin(names: string[]): void {
    this.createdAt = Date.now();
    this.file = `match-${this.createdAt}-${newGameId()}.tun`;
    this.text = '';
    this.names = [...names];
  }

  end(): void {
    this.file = '';
    this.text = '';
  }

  add(log: RoundLog): void {
    if (log.inputs.length === 0 && log.kills.length === 0) return;
    if (!this.file) this.begin(this.names);
    const piece = block(log, this.names.slice(0, log.tanks));
    this.text += piece;
    const before = this.stored.get(this.file) ?? [];
    const records = parseRecording(piece, this.file, this.createdAt, 'local', before.length);
    this.stored.set(this.file, [...before, ...records]);
    void saveGame(this.file, this.text).then((saved) => {
      if (!saved) this.onError?.('could not store the game in this browser');
    });
  }

  async importFiles(files: RecordingFile[]): Promise<ImportResult> {
    this.loaded ??= this.load();
    await this.loaded;
    let records = 0;
    const saved: StoredImport[] = [];
    const newest = files
      .filter(({ path }) => isRecording(path))
      .map(({ file, path }) => ({
        file,
        path,
        createdAt: fileTime(path, file.lastModified || Date.now()),
      }))
      .sort((a, b) => b.createdAt - a.createdAt)
      .slice(0, MAX_IMPORTS);
    for (const { file, path, createdAt } of newest) {
      const stamp = `${file.lastModified}:${file.size}`;
      if (this.stamps.get(path) === stamp) continue;
      this.stamps.set(path, stamp);
      let text: string;
      let parsed: RoundRecord[];
      try {
        text = await readRecording(file);
        parsed = parseRecording(text, path, createdAt, 'imported');
      } catch {
        continue;
      }
      if (parsed.length === 0) continue;
      this.takeImport(path, parsed);
      saved.push({ path, text, createdAt, stamp });
      records += parsed.length;
    }
    this.trimImports();
    await saveImports(saved);
    return { records, files: saved.length };
  }

  async clearImports(): Promise<void> {
    this.loaded ??= this.load();
    await this.loaded;
    this.imported.clear();
    this.stamps.clear();
    await clearStored();
  }

  private trimImports(): void {
    const newest = new Map<string, number>();
    for (const record of this.imported.values()) newest.set(record.gameId, record.createdAt);
    const surplus = [...newest].sort((a, b) => b[1] - a[1]).slice(MAX_IMPORTS);
    for (const [path] of surplus) {
      for (const [id, record] of this.imported) {
        if (record.gameId === path) this.imported.delete(id);
      }
    }
  }

  private takeImport(path: string, records: RoundRecord[]): void {
    for (const [id, record] of this.imported) {
      if (record.gameId === path) this.imported.delete(id);
    }
    for (const record of records) this.imported.set(record.id, record);
  }

  async rounds(): Promise<RoundRecord[]> {
    this.loaded ??= this.load();
    await this.loaded;
    return [...[...this.stored.values()].flat(), ...this.imported.values()];
  }

  async remove(gameId: string): Promise<void> {
    this.stored.delete(gameId);
    if (gameId === this.file) this.end();
    await deleteGames([gameId]);
  }

  async clear(): Promise<void> {
    this.stored.clear();
    this.end();
    await clearGames();
  }

  private async load(): Promise<void> {
    for (const { name, text } of await loadGames()) {
      if (this.stored.has(name)) continue;
      this.stored.set(name, parseRecording(text, name, fileTime(name, 0), 'local'));
    }
    for (const item of await loadImports()) {
      this.takeImport(item.path, parseRecording(item.text, item.path, item.createdAt, 'imported'));
      this.stamps.set(item.path, item.stamp);
    }
  }
}
