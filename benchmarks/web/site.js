// What the pages share: calls to the store of the site.
export async function api(path, method = 'GET', data) {
  const answer = await fetch('/api/' + path, { method, body: data && JSON.stringify(data), headers: data && { 'Content-Type': 'application/json' } });
  if (!answer.ok) throw new Error('The service did not answer. Please try again.');
  return answer.json();
}

// make('button', { className: 'main', onclick }, 'Save', icon)
export function make(tag, set = {}, ...inside) {
  const element = Object.assign(document.createElement(tag), set);
  element.append(...inside);
  return element;
}

// A short message in the corner, as after saving.
export function note(text) {
  document.querySelector('.note')?.remove();
  const box = make('div', { className: 'note', role: 'status' }, text);
  document.body.append(box);
  setTimeout(() => box.remove(), 5000);
}
