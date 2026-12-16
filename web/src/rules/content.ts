import en from '../../../docs/rules/en.md?raw';
import sk from '../../../docs/rules/sk.md?raw';

const files = import.meta.glob('../../../docs/rules/media/*.{gif,png}', {
  eager: true,
  query: '?url',
  import: 'default',
}) as Record<string, string>;

const media = new Map(
  Object.entries(files).map(([path, url]) => [`media/${path.split('/').pop()}`, url]),
);

export function rulesSource(lang: number): string {
  return lang === 1 ? sk : en;
}

export function rulesMedia(): Map<string, string> {
  return media;
}
