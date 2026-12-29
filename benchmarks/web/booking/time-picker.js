// A web component with a shadow DOM, as design systems ship them. It tells the page its choice with the event "change".
import { api, make } from '/site.js';

customElements.define('time-picker', class extends HTMLElement {
  async connectedCallback() {
    const root = this.attachShadow({ mode: 'open' });
    root.innerHTML = `<style>
      div { display: flex; flex-wrap: wrap; gap: .5rem; margin-bottom: 1rem; }
      button { padding: .5rem .9rem; font: inherit; color: inherit; background: #fff; border: 1px solid #a9b2c1; border-radius: .5rem; cursor: pointer; }
      button:hover:enabled { background: #e8effc; }
      button:focus-visible { outline: 3px solid #8ab0f7; }
      button:disabled { opacity: .45; text-decoration: line-through; cursor: default; }
      [aria-selected=true], [aria-pressed=true] { color: #fff !important; background: #1f56c9 !important; }
    </style><div role="tablist" aria-label="Day"></div><div role="group" aria-label="Time"></div>`;
    [this.tabs, this.times] = root.querySelectorAll('div');
    this.days = await api('days');
    this.show(this.days[0]);
  }

  show(day) {
    this.tabs.replaceChildren(...this.days.map(other => make('button', { role: 'tab', ariaSelected: String(other === day), onclick: () => this.show(other) }, other.name)));
    this.times.replaceChildren(...day.times.map(({ time, free }) => make('button', {
      disabled: !free, ariaPressed: String(this.choice?.day === day.name && this.choice.time === time),
      onclick: () => { this.choice = { day: day.name, time }; this.show(day); this.dispatchEvent(new CustomEvent('change', { detail: this.choice })); },
    }, time)));
  }
});
