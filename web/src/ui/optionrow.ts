export function optionRow(
  labelText: string,
  hint: string,
  control: HTMLInputElement | HTMLSelectElement,
): HTMLLabelElement {
  const label = document.createElement('label');
  label.className = 'opt';
  label.title = hint;
  if (control instanceof HTMLInputElement && control.type === 'checkbox') label.append(control, ` ${labelText}`);
  else label.append(`${labelText} `, control);
  return label;
}
