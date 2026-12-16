import { rulesMedia, rulesSource } from './content';
import { renderMarkdown, splitProboj } from './markdown';

export function renderRules(box: HTMLElement, lang: number, proboj: boolean): void {
  const markdown = splitProboj(rulesSource(lang), proboj);
  box.replaceChildren(renderMarkdown(markdown, rulesMedia()));
}
