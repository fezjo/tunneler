export const BUBBLE_CHARS = 22;
export const BUBBLE_LINES = 3;
const ELLIPSIS = '...';
const UNDRAWN = /[^A-Z0-9._\s-]/g;

export function bubbleLines(text: string, width: number, maxLines: number): string[] {
  const lines: string[] = [];
  let line = '';
  for (const word of text.toUpperCase().replace(UNDRAWN, ' ').split(/\s+/).filter(Boolean)) {
    for (let rest = word; rest.length > 0; rest = rest.slice(width)) {
      const piece = rest.slice(0, width);
      if (line === '') line = piece;
      else if (line.length + 1 + piece.length <= width) line += ` ${piece}`;
      else {
        lines.push(line);
        line = piece;
      }
    }
  }
  if (line !== '') lines.push(line);
  if (lines.length <= maxLines) return lines;
  const kept = lines.slice(0, maxLines);
  const last = kept[maxLines - 1];
  kept[maxLines - 1] = last.slice(0, Math.max(0, width - ELLIPSIS.length)) + ELLIPSIS;
  return kept;
}
