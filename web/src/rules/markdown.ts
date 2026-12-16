const PROBOJ_OPEN = '<!-- doc:proboj -->';
const PROBOJ_CLOSE = '<!-- /doc -->';

export function splitProboj(markdown: string, show: boolean): string {
  let out = '';
  let at = 0;
  for (;;) {
    const open = markdown.indexOf(PROBOJ_OPEN, at);
    if (open < 0) {
      out += markdown.slice(at);
      break;
    }
    const close = markdown.indexOf(PROBOJ_CLOSE, open + PROBOJ_OPEN.length);
    if (close < 0) {
      out += markdown.slice(at);
      break;
    }
    out += markdown.slice(at, open);
    if (show) out += markdown.slice(open + PROBOJ_OPEN.length, close);
    at = close + PROBOJ_CLOSE.length;
  }
  const text = out.replace(/<!--[\s\S]*?-->/g, '');
  return show ? text : text.trimEnd();
}

export function renderMarkdown(markdown: string, media: Map<string, string>): DocumentFragment {
  const lines = markdown.split(/\r?\n/);
  const out = document.createDocumentFragment();
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.trim() === '') {
      i++;
      continue;
    }
    if (line.startsWith('```')) {
      const code = [];
      i++;
      while (i < lines.length && !lines[i].startsWith('```')) code.push(lines[i++]);
      i++;
      const pre = document.createElement('pre');
      const block = document.createElement('code');
      block.textContent = code.join('\n');
      pre.append(block);
      out.append(pre);
      continue;
    }
    const heading = /^(#{1,3})\s+(.*)$/.exec(line);
    if (heading) {
      const el = document.createElement(`h${heading[1].length}`);
      appendInline(el, heading[2]);
      out.append(el);
      i++;
      continue;
    }
    if (line.startsWith('- ')) {
      const list = document.createElement('ul');
      while (i < lines.length && lines[i].startsWith('- ')) {
        const item = document.createElement('li');
        appendInline(item, lines[i].slice(2));
        list.append(item);
        i++;
      }
      out.append(list);
      continue;
    }
    const image = /^!\[([^\]]*)\]\(([^)]+)\)$/.exec(line);
    if (image) {
      const box = document.createElement('p');
      box.className = 'rules-image';
      const img = document.createElement('img');
      img.alt = image[1];
      img.loading = 'lazy';
      img.src = media.get(image[2]) ?? image[2];
      box.append(img);
      out.append(box);
      i++;
      continue;
    }
    const paragraph: string[] = [line];
    i++;
    while (i < lines.length) {
      const next = lines[i];
      if (
        next.trim() === '' ||
        next.startsWith('#') ||
        next.startsWith('- ') ||
        next.startsWith('```') ||
        /^!\[([^\]]*)\]\(([^)]+)\)$/.test(next)
      ) {
        break;
      }
      paragraph.push(next);
      i++;
    }
    const p = document.createElement('p');
    appendInline(p, paragraph.join(' '));
    out.append(p);
  }
  return out;
}

type Inline =
  | { kind: 'text'; text: string }
  | { kind: 'code'; text: string }
  | { kind: 'strong' | 'em'; children: Inline[] };

const EMPHASIS = /^(\*\*[^*]+\*\*|\*[^*]+\*)/;

export function parseInline(text: string): Inline[] {
  const spans: Inline[] = [];
  let plain = '';
  let i = 0;

  const flush = (): void => {
    if (plain !== '') spans.push({ kind: 'text', text: plain });
    plain = '';
  };

  while (i < text.length) {
    if (text[i] === '`') {
      const open = tickRun(text, i);
      const close = closesAt(text, i + open, open);
      if (close < 0) {
        plain += text.slice(i, i + open);
        i += open;
      } else {
        flush();
        const inner = text.slice(i + open, close);
        const padded = inner.startsWith(' ') && inner.endsWith(' ') && inner.trim() !== '';
        spans.push({ kind: 'code', text: padded ? inner.slice(1, -1) : inner });
        i = close + open;
      }
      continue;
    }
    const emphasis = text[i] === '*' ? EMPHASIS.exec(text.slice(i)) : null;
    if (emphasis) {
      flush();
      const strong = emphasis[0].startsWith('**');
      const edge = strong ? 2 : 1;
      spans.push({
        kind: strong ? 'strong' : 'em',
        children: parseInline(emphasis[0].slice(edge, -edge)),
      });
      i += emphasis[0].length;
      continue;
    }
    plain += text[i];
    i++;
  }
  flush();
  return spans;
}

function tickRun(text: string, at: number): number {
  let end = at;
  while (text[end] === '`') end++;
  return end - at;
}

function closesAt(text: string, from: number, size: number): number {
  for (let at = from; at < text.length; ) {
    if (text[at] !== '`') {
      at++;
      continue;
    }
    const run = tickRun(text, at);
    if (run === size) return at;
    at += run;
  }
  return -1;
}

function appendInline(parent: Node, text: string): void {
  for (const span of parseInline(text)) appendSpan(parent, span);
}

function appendSpan(parent: Node, span: Inline): void {
  if (span.kind === 'text') {
    parent.appendChild(document.createTextNode(span.text));
  } else if (span.kind === 'code') {
    const code = document.createElement('code');
    code.textContent = span.text;
    parent.appendChild(code);
  } else {
    const el = document.createElement(span.kind);
    for (const child of span.children) appendSpan(el, child);
    parent.appendChild(el);
  }
}
