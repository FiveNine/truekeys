/* truekeys neon logo library.
 * Draws the neon keycap, the "truekeys" tube lettering and the sign lockup as SVG strings.
 * Works in the browser (window.TK) and in node (globalThis.TK). No fonts, no scripts in the
 * output: the flicker is plain CSS inside the SVG, so it also plays in a GitHub README <img>.
 */
(function (g) {
  const n = v => +(+v).toFixed(2);
  const rr = (x, y, w, h, r) => { r = Math.min(r, w / 2, h / 2);
    return `M${n(x + r)} ${n(y)}H${n(x + w - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w)} ${n(y + r)}V${n(y + h - r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + w - r)} ${n(y + h)}H${n(x + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x)} ${n(y + h - r)}V${n(y + r)}A${n(r)} ${n(r)} 0 0 1 ${n(x + r)} ${n(y)}Z`; };
  const st = (o, c, a = 1) => `<stop offset="${o}" stop-color="${c}" stop-opacity="${a}"/>`;

  const PAL = { pink: '#ff4fb4', cyan: '#3ff0ff', bg1: '#2b1048', bg2: '#0b0515' };

  /* cap geometry: wall seams start and end exactly on both rounded corners */
  const CAP = (() => {
    const O = { x: 42, y: 42, w: 116, h: 116, r: 26 }, F = { x: 60, y: 56, w: 80, h: 72, r: 15 };
    const a = Math.PI * 3 / 4;
    const oc = [O.x + O.r, O.y + O.h - O.r], fc = [F.x + F.r, F.y + F.h - F.r];
    const p1 = [fc[0] + F.r * Math.cos(a), fc[1] + F.r * Math.sin(a)];
    const p2 = [oc[0] + O.r * Math.cos(a), oc[1] + O.r * Math.sin(a)];
    const seam = (p, q) => `M${n(p[0])} ${n(p[1])}L${n(q[0])} ${n(q[1])}`;
    const mir = p => [200 - p[0], p[1]];
    return { outline: rr(O.x, O.y, O.w, O.h, O.r), face: rr(F.x, F.y, F.w, F.h, F.r),
      seams: seam(p1, p2) + seam(mir(p1), mir(p2)), arrow: 'M100 70 L121 92 H110 V113 H90 V92 H79 Z' };
  })();

  /* monoline tube letters. Baseline y=0, x-height 32, ascender 48, descender 15. */
  const LET = {
    t: { w: 19, d: 'M7 -44V-9Q7 0 16 0H19M0 -32H19' },
    r: { w: 17, d: 'M0 0V-19Q0 -32 13 -32H17' },
    u: { w: 24, d: 'M0 -32V-13Q0 0 12 0Q24 0 24 -13V-32M24 -13V0' },
    e: { w: 27, d: 'M1 -16H27A13 16 0 1 0 23.5 -5' },
    k: { w: 22, d: 'M0 -48V0M21 -32L2 -13M8 -19L22 0' },
    y: { w: 24, d: 'M0 -32V-13Q0 -1 12 -1Q24 -1 24 -13M24 -32V3Q24 15 12 15Q5 15 2 11' },
    s: { w: 24, d: 'M23 -28Q19 -32 12 -32Q2 -32 2 -24Q2 -18 12 -16.5Q24 -15 24 -8Q24 0 12 0Q4 0 0 -4' },
  };
  const GAP = 10;
  const WORD = [['t', 'true'], ['r', 'true'], ['u', 'true'], ['e', 'true'],
                ['k', 'keys'], ['e', 'keys'], ['y', 'keys', 1], ['s', 'keys']];
  const WORD_W = WORD.reduce((s, [c]) => s + LET[c].w, 0) + GAP * (WORD.length - 1);

  /* Flicker. Hard cuts (steps), never fades. Off still shows the unlit glass.
     Cap outline strikes first, then the arrow, then "true", then "keys".
     Afterwards the y misbehaves now and then. */
  const FLICKER = `
.tk-cap,.tk-arrow,.tk-true,.tk-keys{animation-timing-function:steps(1,end);animation-fill-mode:both}
.tk-cap{animation-name:tkCap;animation-duration:1.4s;animation-delay:.35s}
.tk-arrow{animation-name:tkArrow;animation-duration:1.1s;animation-delay:1s}
.tk-true{animation-name:tkTrue;animation-duration:1.3s;animation-delay:1.45s}
.tk-keys{animation-name:tkKeys;animation-duration:1.7s;animation-delay:1.9s}
.tk-bad{animation:tkBad 9s steps(1,end) 4.8s infinite}
@keyframes tkCap{0%{opacity:0}4%{opacity:.9}7%{opacity:0}15%{opacity:.4}18%{opacity:0}27%{opacity:1}30%{opacity:.15}34%{opacity:1}46%{opacity:.55}48%{opacity:1}100%{opacity:1}}
@keyframes tkArrow{0%{opacity:0}6%{opacity:.8}10%{opacity:0}24%{opacity:1}28%{opacity:0}33%{opacity:1}100%{opacity:1}}
@keyframes tkTrue{0%{opacity:0}5%{opacity:1}8%{opacity:0}13%{opacity:1}15%{opacity:.3}24%{opacity:.3}27%{opacity:0}40%{opacity:1}43%{opacity:.5}45%{opacity:1}100%{opacity:1}}
@keyframes tkKeys{0%{opacity:0}3%{opacity:.75}5%{opacity:0}18%{opacity:0}20%{opacity:1}23%{opacity:0}28%{opacity:.35}31%{opacity:0}46%{opacity:1}100%{opacity:1}}
@keyframes tkBad{0%{opacity:1}1%{opacity:.12}2%{opacity:1}3.2%{opacity:.35}4%{opacity:.08}5.5%{opacity:1}31%{opacity:1}31.6%{opacity:.4}32.2%{opacity:1}100%{opacity:1}}
@media (prefers-reduced-motion:reduce){.tk-cap,.tk-arrow,.tk-true,.tk-keys,.tk-bad{animation:none!important;opacity:1!important}}`;

  /* one glass tube: unlit glass underneath, then the lit stack (bloom, glow, tube, white-hot core) */
  function tube(P, d, c, w, o = {}) {
    const glass = `<path d="${d}" stroke="${c}" stroke-opacity=".16" stroke-width="${w}"/>` +
                  `<path d="${d}" stroke="#ffffff" stroke-opacity=".08" stroke-width="${n(w * .3)}"/>`;
    const lit = (o.sm ? '' : `<path d="${d}" stroke="${c}" stroke-width="${n(w * 3.6)}" stroke-opacity=".32" filter="url(#${P}B)"/>`) +
      `<path d="${d}" stroke="${c}" stroke-width="${n(w * 1.9)}" stroke-opacity="${o.sm ? .55 : .8}" filter="url(#${P}G)"/>` +
      `<path d="${d}" stroke="${c}" stroke-width="${n(w)}"/>` +
      `<path d="${d}" stroke="#ffffff" stroke-opacity="${o.sm ? .7 : .85}" stroke-width="${n(w * (o.sm ? .3 : .36))}"/>`;
    const litG = o.bad ? `<g class="tk-${o.part}"><g class="tk-bad">${lit}</g></g>` : `<g class="tk-${o.part}">${lit}</g>`;
    return `<g fill="none" stroke-linecap="round" stroke-linejoin="round">${o.sm ? '' : glass}${litG}</g>`;
  }

  function defs(P, sm, wide) {
    const FR = `filterUnits="userSpaceOnUse" x="-200" y="-200" width="${wide ? 1200 : 600}" height="${wide ? 800 : 600}"`;
    return `<filter id="${P}B" ${FR}><feGaussianBlur stdDeviation="${sm ? 4 : 7.5}"/></filter>` +
      `<filter id="${P}G" ${FR}><feGaussianBlur stdDeviation="${sm ? 1.6 : 2.4}"/></filter>` +
      `<radialGradient id="${P}bg" cx=".5" cy=".32" r=".85">${st(0, PAL.bg1)}${st(1, PAL.bg2)}</radialGradient>` +
      `<radialGradient id="${P}sp" cx=".5" cy=".5" r=".5">${st(0, PAL.pink, .3)}${st(.6, PAL.pink, .08)}${st(1, PAL.pink, 0)}</radialGradient>` +
      `<radialGradient id="${P}sc" cx=".5" cy=".5" r=".5">${st(0, PAL.cyan, .16)}${st(1, PAL.cyan, 0)}</radialGradient>`;
  }

  function capTubes(P, sm) {
    const w = sm ? 7.5 : 4.4;
    return tube(P, CAP.outline, PAL.pink, w, { sm, part: 'cap' }) +
      tube(P, CAP.face, PAL.pink, w, { sm, part: 'cap' }) +
      (sm ? '' : tube(P, CAP.seams, PAL.pink, w, { sm, part: 'cap' })) +
      tube(P, CAP.arrow, PAL.cyan, w, { sm, part: 'arrow' });
  }

  function wordTubes(P, w) {
    let x = 0, s = '';
    for (const [c, part, bad] of WORD) {
      s += `<g transform="translate(${x} 0)">${tube(P, LET[c].d, part === 'true' ? PAL.cyan : PAL.pink, w, { part, bad })}</g>`;
      x += LET[c].w + GAP;
    }
    return s;
  }

  /* the sign contents (cap + word) laid out in a 400x200 frame, plus the wall light */
  function signContent(P, wallLight = true) {
    /* balanced: equal margins left and right of the content on the 388-wide tile */
    const cs = .78, ts = .83, gap = 26, margin = (388 - (116 * cs + gap + WORD_W * ts)) / 2;
    const cx = 6 + margin + 58 * cs, tx = 6 + margin + 116 * cs + gap, base = 100 + 16.5 * ts;
    return (wallLight ? `<g class="tk-cap"><ellipse cx="${n(cx)}" cy="100" rx="96" ry="84" fill="url(#${P}sp)"/></g>` +
      `<g class="tk-true"><ellipse cx="${n(tx + 50)}" cy="100" rx="90" ry="62" fill="url(#${P}sc)"/></g>` +
      `<g class="tk-keys"><ellipse cx="${n(tx + 160)}" cy="100" rx="90" ry="62" fill="url(#${P}sp)" opacity=".6"/></g>` : '') +
      `<g transform="translate(${n(cx)} 100) scale(${cs}) translate(-100 -100)">${capTubes(P, false)}</g>` +
      `<g transform="translate(${n(tx)} ${n(base)}) scale(${ts})">${wordTubes(P, n(4.4 * cs / ts))}</g>`;
  }

  /* the tubes' bounding box on the sign's frame (centre lines, without glow) */
  function signBox() {
    const cs = .78, ts = .83, gap = 26, margin = (388 - (116 * cs + gap + WORD_W * ts)) / 2;
    const cx = 6 + margin + 58 * cs, tx = 6 + margin + 116 * cs + gap;
    return { x: cx - 58 * cs, y: 100 - 58 * cs, w: 116 * cs + gap + WORD_W * ts, h: 116 * cs };
  }

  const style = animate => animate ? `<style>${FLICKER}</style>` : '';

  /* wide lockup on its own tile: README header, release pages, installer banner */
  function sign({ P = 'tks', animate = true } = {}) {
    const T = rr(6, 26, 388, 148, 38);
    return { vb: '4 24 392 152', w: 392, h: 152, body: `${style(animate)}<defs>${defs(P, false, true)}<clipPath id="${P}cl"><path d="${T}"/></clipPath></defs>` +
      `<path d="${T}" fill="url(#${P}bg)"/><g clip-path="url(#${P}cl)">${signContent(P)}</g>` +
      `<path d="${rr(6.6, 26.6, 386.8, 146.8, 37.4)}" fill="none" stroke="#ffffff" stroke-opacity=".07" stroke-width="1.2"/>` };
  }

  /* the sign without its tile or wall light: just the tubes, for drawing on another background.
     `margin` (sign units) leaves room for the glow around the tubes. */
  function bare({ P = 'tkb', margin = 32 } = {}) {
    const b = signBox(), m = margin;
    return { vb: `${n(b.x - m)} ${n(b.y - m)} ${n(b.w + 2 * m)} ${n(b.h + 2 * m)}`, w: n(b.w + 2 * m), h: n(b.h + 2 * m),
      box: b, body: `<defs>${defs(P, false, true)}</defs>${signContent(P, false)}` };
  }

  /* 2:1 full-bleed wall, for GitHub's social preview (1280x640) */
  function social({ P = 'tko', animate = false } = {}) {
    return { vb: '0 0 640 320', w: 640, h: 320, body: `${style(animate)}<defs>${defs(P, false, true)}</defs>` +
      `<rect width="640" height="320" fill="url(#${P}bg)"/>` +
      `<g transform="translate(320 160) scale(1.45) translate(-200 -100)">${signContent(P)}</g>` };
  }

  /* square app icon; sm = the optical cut for 48 px and below */
  function icon({ P = 'tki', sm = false, animate = false } = {}) {
    const T = rr(12, 12, 176, 176, 40);
    return { vb: '0 0 200 200', w: 200, h: 200, body: `${style(animate)}<defs>${defs(P, sm, false)}<clipPath id="${P}cl"><path d="${T}"/></clipPath></defs>` +
      `<path d="${T}" fill="url(#${P}bg)"/><g clip-path="url(#${P}cl)"><g class="tk-cap"><ellipse cx="100" cy="102" rx="92" ry="86" fill="url(#${P}sp)"/></g>${capTubes(P, sm)}</g>` +
      `<path d="${rr(12.6, 12.6, 174.8, 174.8, 39.4)}" fill="none" stroke="#ffffff" stroke-opacity=".07" stroke-width="1.2"/>` };
  }

  /* the app icon without its tile: just the cap's tubes on a transparent background, filling the
     square. `margin` (cap units) leaves room for the glow; sm = the cut for small sizes. */
  function capIcon({ P = 'tkc', sm = false, margin = sm ? 13 : 26 } = {}) {
    const m = margin, side = 116 + 2 * m;
    return { vb: `${n(42 - m)} ${n(42 - m)} ${n(side)} ${n(side)}`, w: n(side), h: n(side),
      body: `<defs>${defs(P, sm, false)}</defs>${capTubes(P, sm)}` };
  }

  const doc = (a, title) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${a.vb}" width="${a.w * 2}" height="${a.h * 2}" role="img" aria-label="${title}"><title>${title}</title>${a.body}</svg>\n`;
  const inline = (a, cls = '') => `<svg ${cls ? `class="${cls}" ` : ''}viewBox="${a.vb}" role="img" aria-label="truekeys">${a.body}</svg>`;

  g.TK = { sign, social, icon, capIcon, bare, signBox, doc, inline, WORD_W };
})(typeof window !== 'undefined' ? window : globalThis);
