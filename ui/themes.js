'use strict';
/* Shared by Term Pro and Term Pro - Diagnostics: themes, accent colours and
   the pickers on the Settings page. The backdrop of each theme is in style.css
   ([data-theme="..."]); keep the ids in step with src/themes.rs. */

const THEMES = [
  { id: 'dark',     name: 'Dark Purple', accent: 'purple', hue: '#b4a0ff' },
  { id: 'orange',   name: 'Dark Orange', accent: 'orange', hue: '#ff9b62' },
  { id: 'red',      name: 'Dark Red',    accent: 'red',    hue: '#ff7b84' },
  { id: 'blue',     name: 'Dark Blue',   accent: 'blue',   hue: '#60cdff' },
  { id: 'green',    name: 'Dark Green',  accent: 'green',  hue: '#6ccb5f' },
  { id: 'teal',     name: 'Dark Teal',   accent: 'teal',   hue: '#4fd6c6' },
  { id: 'graphite', name: 'Graphite',    accent: 'blue',   hue: '#c9c9c9' },
  { id: 'light',    name: 'Light',       accent: null,     hue: '#005fb8', light: true },
];
const ACCENTS = {
  blue:   { dark: '#60cdff', light: '#005fb8' },
  purple: { dark: '#b4a0ff', light: '#6b4fd8' },
  green:  { dark: '#6ccb5f', light: '#0f7b0f' },
  teal:   { dark: '#4fd6c6', light: '#00786f' },
  amber:  { dark: '#f7c55a', light: '#9d5d00' },
  orange: { dark: '#ff9b62', light: '#c74b00' },
  red:    { dark: '#ff7b84', light: '#c42b1c' },
  pink:   { dark: '#ff8ac4', light: '#bf0077' },
};

const ThemeKit = {
  get(id) { return THEMES.find(t => t.id === id) || THEMES[0]; },

  /** The theme and accent last applied. */
  current: { theme: 'dark', accent: 'blue' },

  /** Paints the theme + accent onto the page. */
  apply(themeId, accent) {
    const t = ThemeKit.get(themeId);
    ThemeKit.current = { theme: t.id, accent };
    const mode = t.light ? 'light' : 'dark';
    document.body.dataset.theme = t.id;
    document.body.dataset.mode = mode;
    const a = ACCENTS[accent] || ACCENTS.blue;
    document.documentElement.style.setProperty('--accent', a[mode]);
    $$('.themes button').forEach(b => b.classList.toggle('on', b.dataset.v === t.id));
    $$('.swatches button').forEach(b => b.classList.toggle('on', b.dataset.v === accent));
  },

  /** Fills the theme tiles and accent swatches. onTheme(id, matchingAccent) / onAccent(key). */
  build(themeBox, accentBox, onTheme, onAccent) {
    THEMES.forEach(t => {
      const b = document.createElement('button');
      b.dataset.v = t.id; b.dataset.theme = t.id; b.title = t.name;
      b.innerHTML = `<i style="background:${t.hue}"></i><span>${t.name}</span>`;
      b.onclick = () => onTheme(t.id, t.accent);
      themeBox.appendChild(b);
    });
    Object.keys(ACCENTS).forEach(k => {
      const b = document.createElement('button');
      b.dataset.v = k; b.title = k[0].toUpperCase() + k.slice(1);
      b.style.background = ACCENTS[k].dark;
      b.onclick = () => onAccent(k);
      accentBox.appendChild(b);
    });
    ThemeKit.apply(ThemeKit.current.theme, ThemeKit.current.accent); // mark the current choice
  },
};
