// Line icons drawn in the spirit of SF Symbols (16pt grid, 1.4pt stroke, round caps).
// Monochrome: they take `currentColor`.

const S = (body: string, size = 16) =>
  `<svg class="sym" width="${size}" height="${size}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;

export const icons = {
  play: () => S(`<path d="M5 3.2v9.6a.6.6 0 0 0 .9.5l7.6-4.8a.6.6 0 0 0 0-1L5.9 2.7a.6.6 0 0 0-.9.5z" fill="currentColor" stroke="none"/>`),
  stop: () => S(`<rect x="3.5" y="3.5" width="9" height="9" rx="1.6" fill="currentColor" stroke="none"/>`),
  camera: () => S(`<path d="M2.2 5.6c0-.7.5-1.2 1.2-1.2h1.8l1-1.5h3.6l1 1.5h1.8c.7 0 1.2.5 1.2 1.2v6.2c0 .7-.5 1.2-1.2 1.2H3.4c-.7 0-1.2-.5-1.2-1.2z"/><circle cx="8" cy="8.5" r="2.3"/>`),
  hand: () => S(`<path d="M6.2 8.6V3.4a1 1 0 0 1 2 0v4.2"/><path d="M8.2 7.2V6.4a1 1 0 0 1 2 0v1.4"/><path d="M10.2 7.4a1 1 0 0 1 2 0v2.4c0 2.4-1.6 4-3.9 4-1.6 0-2.5-.7-3.4-2L3.6 9.6a1 1 0 0 1 1.5-1.3l1.1 1.1"/>`),
  game: () => S(`<path d="M4.6 4.6h6.8a3 3 0 0 1 2.9 2.3l.6 2.8a1.8 1.8 0 0 1-3.2 1.4l-1-1.3H5.3l-1 1.3a1.8 1.8 0 0 1-3.2-1.4l.6-2.8a3 3 0 0 1 2.9-2.3z"/><path d="M5.2 6.6v2M4.2 7.6h2"/><circle cx="10.6" cy="7" r=".2" fill="currentColor"/><circle cx="11.6" cy="8.2" r=".2" fill="currentColor"/>`),
  folder: () => S(`<path d="M1.9 4.4c0-.6.5-1.1 1.1-1.1h3l1.3 1.4h5.7c.6 0 1.1.5 1.1 1.1v6.3c0 .6-.5 1.1-1.1 1.1H3c-.6 0-1.1-.5-1.1-1.1z"/>`),
  search: () => S(`<circle cx="7" cy="7" r="4.2"/><path d="M10.1 10.1 13.6 13.6"/>`, 13),
  trash: () => S(`<path d="M3 4.4h10M6.3 4.4V3.2h3.4v1.2M4.3 4.4l.6 8.4c0 .5.5.9 1 .9h4.2c.5 0 1-.4 1-.9l.6-8.4"/>`),
  warn: () => S(`<path d="M8 2.6 14 13H2z"/><path d="M8 6.6v3M8 11.4v.1"/>`),
  photo: (n = 16) => S(`<rect x="2" y="3" width="12" height="10" rx="1.6"/><path d="m2.4 11.4 3.3-3.3 2.4 2.4 1.6-1.6 3.9 3.5"/><circle cx="10.6" cy="6" r="1"/>`, n),
  console: (n = 16) => S(`<rect x="2" y="2.8" width="12" height="10.4" rx="1.6"/><path d="m4.6 6.2 2 1.8-2 1.8M8.2 10h3.2"/>`, n),
  checklist: (n = 16) => S(`<path d="m2.6 4.4 1 1 1.8-2M2.6 9.4l1 1 1.8-2M7.6 4.6h5.8M7.6 9.6h5.8"/>`, n),
  hammer: (n = 16) => S(`<path d="M9.4 2.8 13 6.4l-1.5 1.5-3.6-3.6zM8.6 5.4 2.8 11.2a1.1 1.1 0 0 0 1.6 1.6l5.8-5.8"/>`, n),
  flask: (n = 16) => S(`<path d="M6.2 2.4h3.6M6.8 2.4v4L3 12.5a.8.8 0 0 0 .7 1.1h8.6a.8.8 0 0 0 .7-1.1L9.2 6.4v-4M4.8 9.8h6.4"/>`, n),
  sidebarEmpty: (n = 16) => S(`<path d="M3 3.5h10v9H3zM6 3.5v9"/>`, n),
  arrowRepeat: () => S(`<path d="M12.8 7.2A4.8 4.8 0 0 0 4 5M3.2 8.8A4.8 4.8 0 0 0 12 11"/><path d="M3.6 2.6V5.2h2.6M12.4 13.4v-2.6H9.8"/>`),
  sidebar: () => S(`<rect x="1.8" y="3" width="12.4" height="10" rx="2"/><path d="M6 3v10M3.4 5.6h1M3.4 7.6h1"/>`),
  back: () => S(`<path d="M10 3 5 8l5 5"/>`),
  forward: () => S(`<path d="m6 3 5 5-5 5"/>`),
  wand: (n = 16) => S(`<path d="m2.6 13.4 7.6-7.6M9 4.6l1.2-1.2 2.4 2.4-1.2 1.2zM12.4 1.8v1.6M14.2 3.6h-1.6M13.4 8.4v1.4M14.1 9.1h-1.4M6.6 1.9v1.4M7.3 2.6H5.9"/>`, n),
  gear: (n = 16) => S(`<circle cx="8" cy="8" r="2.1"/><path d="M8 1.8v1.6M8 12.6v1.6M14.2 8h-1.6M3.4 8H1.8M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1M12.4 12.4l-1.1-1.1M4.7 4.7 3.6 3.6"/><circle cx="8" cy="8" r="4.6"/>`, n),
  slider: (n = 16) => S(`<path d="M2.4 4.6h6M11.6 4.6h2M2.4 11.4h2M7.6 11.4h6"/><circle cx="10" cy="4.6" r="1.6"/><circle cx="6" cy="11.4" r="1.6"/>`, n),
  network: (n = 16) => S(`<circle cx="8" cy="8" r="6"/><path d="M2 8h12M8 2c1.8 1.7 2.6 3.7 2.6 6S9.8 12.3 8 14C6.2 12.3 5.4 10.3 5.4 8S6.2 3.7 8 2z"/>`, n),
  drive: (n = 16) => S(`<rect x="2" y="4" width="12" height="8" rx="1.8"/><path d="M4.6 9.4h.1M7 9.4h4.4"/>`, n),
  plus: () => S(`<path d="M8 3.5v9M3.5 8h9"/>`),
  minus: () => S(`<path d="M3.5 8h9"/>`),
  record: () => S(`<circle cx="8" cy="8" r="4.4" fill="currentColor" stroke="none"/>`),
  chevrons: () => `<svg class="sym" width="7" height="10" viewBox="0 0 7 10" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M1.2 3.6 3.5 1.3l2.3 2.3M1.2 6.4 3.5 8.7l2.3-2.3"/></svg>`,
};
