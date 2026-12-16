import qrcode from 'qrcode-generator';

export interface QrEntry {
  label: string;
  url: string;
}

const INVERTED_KEY = 'tunneler.qr.inverted';

let entries: QrEntry[] = [];
let inverted = localStorage.getItem(INVERTED_KEY) !== '0';
let wired = false;

export function openQr(next: QrEntry[]): void {
  if (!wired) {
    wired = true;
    (document.getElementById('qr-invert') as HTMLButtonElement).addEventListener('click', () => {
      inverted = !inverted;
      localStorage.setItem(INVERTED_KEY, inverted ? '1' : '0');
      render();
    });
    (document.getElementById('qr-close') as HTMLButtonElement).addEventListener('click', closeQr);
  }
  entries = next;
  render();
  (document.getElementById('qr') as HTMLElement).hidden = false;
}

function closeQr(): void {
  (document.getElementById('qr') as HTMLElement).hidden = true;
}

function render(): void {
  const root = document.getElementById('qr-codes') as HTMLElement;
  const note = document.getElementById('qr-note') as HTMLElement;
  root.replaceChildren(...entries.map(code));
  note.hidden = entries.length > 0;
  note.textContent = entries.length ? '' : 'no link another device can open';
  const toggle = document.getElementById('qr-invert') as HTMLButtonElement;
  toggle.textContent = inverted ? 'WHITE ON BLACK' : 'BLACK ON WHITE';
  toggle.classList.toggle('on', inverted);
}

function code({ label, url }: QrEntry): HTMLElement {
  const box = document.createElement('div');
  box.className = inverted ? 'qr-code inverted' : 'qr-code';
  const heading = document.createElement('div');
  heading.className = 'qr-label';
  heading.textContent = label;
  const qr = qrcode(0, 'M');
  qr.addData(url);
  qr.make();
  const image = document.createElement('div');
  image.className = 'qr-image';
  image.innerHTML = qr.createSvgTag({ cellSize: 4, margin: 8, scalable: true });
  const text = document.createElement('div');
  text.className = 'qr-url';
  text.textContent = url;
  box.append(heading, image, text);
  return box;
}
