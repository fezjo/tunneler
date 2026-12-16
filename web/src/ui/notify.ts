let root: HTMLDivElement | null = null;

type Tone = 'negative' | 'positive' | 'neutral';

/// Show a notice over whatever screen is open. It stays until clicked or a few
/// seconds pass.
export function notify(text: string, tone: Tone): void {
  if (!root) {
    root = document.createElement('div');
    root.id = 'notifications';
    document.body.append(root);
  }
  const notice = document.createElement('div');
  notice.className = `notice ${tone}`;
  notice.textContent = text;
  notice.addEventListener('click', () => notice.remove());
  root.append(notice);
  setTimeout(() => notice.remove(), 6000);
}
