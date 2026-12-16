const CAP = 2048;

interface Node {
  key?: string;
  label?: string;
  children?: Node[];
}

const TREE: Node[] = [
  {
    key: 'work',
    children: [
      {
        key: 'sim',
        children: [
          {
            key: 'tick',
            label: 'tick (per tick)',
            children: [
              { key: 'bots' },
              { key: 'step' },
              { key: 'tick-other', label: '_unclassified_' },
            ],
          },
        ],
      },
      { key: 'draw' },
      { key: 'frame-other', label: '_unclassified_' },
    ],
  },
  {
    label: 'net',
    children: [
      { key: 'queue', label: 'queue (wait)' },
      { key: 'decode' },
      {
        key: 'apply',
        children: [{ key: 'inflate' }, { key: 'restore' }],
      },
    ],
  },
];

const samples = new Map<string, number[]>();
let active = false;

export function enablePipeline(): void {
  active = true;
  (window as any).__pipeline = { report, clear };
}

export function clear(): void {
  samples.clear();
}

export function mark(): number {
  return active ? performance.now() : 0;
}

export function record(name: string, ms: number): void {
  if (!active) return;
  let values = samples.get(name);
  if (!values) samples.set(name, (values = []));
  values.push(ms);
  if (values.length > CAP) values.shift();
}

export function add(name: string, start: number): number {
  if (start === 0) return 0;
  const ms = performance.now() - start;
  record(name, ms);
  return ms;
}

export function report(): string {
  const lines: string[] = [];
  const walk = (node: Node, depth: number): void => {
    if (!has(node)) return;
    const values = node.key ? samples.get(node.key) : undefined;
    const stats = values?.length ? ` ${statsLine(values)}` : '';
    if (node.label || node.key) {
      lines.push(`${'  '.repeat(depth)}${node.label ?? node.key}${stats}`);
    }
    for (const child of node.children ?? []) walk(child, depth + 1);
  };
  for (const node of TREE) walk(node, 0);
  return lines.join('\n');
}

function has(node: Node): boolean {
  if (node.key && (samples.get(node.key)?.length ?? 0) > 0) return true;
  return node.children?.some(has) ?? false;
}

function statsLine(values: number[]): string {
  const sorted = [...values].sort((a, b) => a - b);
  const pick = (q: number): number =>
    sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
  return `p50 ${pick(0.5).toFixed(2)}  p95 ${pick(0.95).toFixed(2)}  p99 ${pick(0.99).toFixed(2)}  p997 ${pick(0.997).toFixed(2)}  p100 ${sorted[sorted.length - 1].toFixed(2)} ms  n ${values.length}`;
}
