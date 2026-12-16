import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseInline, splitProboj } from '../src/rules/markdown.ts';

test('a code span opens and closes with the same backtick run', () => {
  assert.deepEqual(parseInline('press `` ` `` now'), [
    { kind: 'text', text: 'press ' },
    { kind: 'code', text: '`' },
    { kind: 'text', text: ' now' },
  ]);
});

test('a backtick run without a matching close stays literal', () => {
  assert.deepEqual(parseInline('a ``b` c'), [{ kind: 'text', text: 'a ``b` c' }]);
});

test('one padding space around a code span is dropped', () => {
  assert.deepEqual(parseInline('`` ` ``'), [{ kind: 'code', text: '`' }]);
  assert.deepEqual(parseInline('`` a ``'), [{ kind: 'code', text: 'a' }]);
});

test('emphasis keeps the code spans inside it', () => {
  assert.deepEqual(parseInline('**hold `fire`**'), [
    {
      kind: 'strong',
      children: [
        { kind: 'text', text: 'hold ' },
        { kind: 'code', text: 'fire' },
      ],
    },
  ]);
});

test('the proboj section is included only when asked for', () => {
  const markdown =
    '# Rules\n\nbase\n<!-- doc:proboj -->\n# Proboj\n\nbots\n<!-- /doc -->\n';
  assert.equal(splitProboj(markdown, false), '# Rules\n\nbase');
  const shown = splitProboj(markdown, true);
  assert.match(shown, /# Proboj/);
  assert.ok(!shown.includes('<!--'));
  assert.equal(splitProboj('# Rules\n\nbase\n', true), '# Rules\n\nbase\n');
});

test('every rules image exists', () => {
  const docs = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'docs', 'rules');
  for (const lang of ['en', 'sk']) {
    const markdown = readFileSync(join(docs, `${lang}.md`), 'utf8');
    for (const match of markdown.matchAll(/!\[[^\]]*\]\(([^)]+)\)/g)) {
      assert.ok(existsSync(join(docs, match[1])), `${lang}: missing ${match[1]}`);
    }
  }
});

test('splitting the real rules leaves no html markers', () => {
  const docs = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'docs', 'rules');
  for (const lang of ['en', 'sk']) {
    const markdown = readFileSync(join(docs, `${lang}.md`), 'utf8');
    for (const show of [false, true]) {
      assert.ok(
        !splitProboj(markdown, show).includes('<!--'),
        `${lang} leaves a marker with show=${show}`,
      );
    }
  }
});

