// Draws the hand of Offhandy, which holds a cursor, for all the places that show it: node scripts/hand.mjs
// At rest it grips the cursor. While Offhandy works it opens, the cursor moves around, and it closes again.
import { writeFileSync } from 'node:fs'

const at = path => new URL(`../${path}`, import.meta.url)
const INK = '#1e1c20'
const CREAM = '#f2edd5'
const LONG = 5.7 // seconds of one round
const OPENS = 0.2
const CLOSES = 4.5
const TAKES = 0.7 // seconds to open, and to close
const LINE = 38 // the line around the cursor
const GAP = 18 // what is free around a finger that lies on the cursor
const EDGE = 44 // the edge around all of it

// ---------------------------------------------------------------- the closed and the open hand: both have the same commands, so one turns into the other

const PALM = [
  'M186 492C186 456 164 434 144 414C104 374 60 300 92 240C130 226 165 213 200 200C234 184 266 167 300 150C334 200 372 236 413 240C427 261 432 292 426 326C416 380 376 412 366 458C364 470 363 480 363 492Q363 500 355 500H194Q186 500 186 492Z',
  'M186 492C186 456 164 434 144 414C132 380 138 340 148 306C154 276 160 252 176 242C216 224 250 219 286 225C326 232 364 246 390 268C408 286 410 322 402 352C392 394 370 420 366 458C364 470 363 480 363 492Q363 500 355 500H194Q186 500 186 492Z',
]
const THUMB = [
  'M144 414C104 374 60 300 92 240C108 210 136 196 170 196C194 196 207 209 206 226C205 243 191 251 174 252C158 253 150 261 150 277Z',
  'M144 414C116 386 76 338 42 296C24 272 20 250 36 240C50 232 64 238 76 252C88 268 98 276 112 286C126 296 138 302 150 306Z',
]
const THUMB_TOP = ['M92 240C108 210 136 196 170 196', 'M42 296C24 272 20 250 36 240']
const NAIL = ['M194 209L176 208C160 207 157 234 173 237L188 239L174 233.5C163 231 165 212 176 212Z', 'M46 240L46 240C46 240 46 240 46 240L46 240L46 240C46 240 46 240 46 240Z']
// Of the folded finger the fold and the tip with their thickness, of the open one the place at the palm and the tip.
const FINGERS = [
  { fold: [269.2, 108.6, 26], tip: [239.6, 146.4, 23], from: [188, 262], to: [164, 104] },
  { fold: [317.3, 145.2, 26], tip: [274.9, 190.5, 23], from: [248, 246], to: [252, 64] },
  { fold: [355.5, 192.3, 25], tip: [315.5, 226.9, 22], from: [308, 252], to: [336, 90] },
  { fold: [382.8, 239.8, 22], tip: [356.5, 258.1, 19], from: [362, 282], to: [412, 166] },
]
const CURSOR = 'M0 0V354L78 279L130 399L183 375L132 258H248Z'
// time, place of the tip and size of the cursor. It clicks where it gets small for a moment
const WAY = [
  [0, 150, 36, 1], [0.7, 150, 36, 1], [1.35, 332, 50, 0.6], [1.55, 332, 50, 0.6], [1.67, 332, 50, 0.48], [1.8, 332, 50, 0.6], [1.95, 332, 50, 0.6],
  [2.5, 34, 44, 0.6], [2.65, 34, 44, 0.6], [3.15, 56, 238, 0.6], [3.3, 56, 238, 0.6], [3.42, 56, 238, 0.48], [3.55, 56, 238, 0.6], [3.7, 56, 238, 0.6], [4.55, 150, 36, 1], [LONG, 150, 36, 1],
]

const n = value => String(+value.toFixed(1))
const say = p => `${n(p[0])} ${n(p[1])}`
const mix = (a, b, k) => a + (b - a) * k
const between = (a, b, k) => a.map((v, i) => mix(v, b[i], k))
const ease = x => x * x * (3 - 2 * x)

/** A line cut into the skin from `p` to `q`, bent through `c`, `thick` in its middle and sharp at its ends. */
function cut(p, c, q, thick) {
  const long = Math.hypot(q[0] - p[0], q[1] - p[1])
  const [x, y] = [((p[1] - q[1]) / long) * thick, ((q[0] - p[0]) / long) * thick]
  return `M${say(p)}Q${say([c[0] + x, c[1] + y])} ${say(q)}Q${say([c[0] - x, c[1] - y])} ${say(p)}Z`
}
const gone = (x, y) => cut([x, y], [x, y], [x + 0.1, y], 0)

const SKIN = [
  // the ball of the hand, and the lines of an open palm
  [cut([410, 304], [402, 346], [370, 384], 6), cut([388, 334], [382, 372], [360, 402], 5)],
  [cut([388, 314], [381, 338], [362, 356], 4.5), cut([384, 316], [318, 324], [270, 272], 5.5)],
  [cut([214, 346], [222, 386], [250, 418], 6), cut([172, 304], [240, 326], [220, 436], 6)],
  [gone(262, 330), cut([180, 292], [262, 312], [338, 374], 5.5)],
  [cut([198, 462], [244, 476], [312, 465], 5), cut([198, 462], [244, 476], [312, 465], 5)],
  [cut([292, 480], [322, 482], [346, 474], 4), cut([292, 480], [322, 482], [346, 474], 4)],
]
const THUMB_SKIN = [
  [cut([118, 222], [131, 229], [135, 246], 4), cut([78, 326], [86, 306], [104, 296], 4)],
  [cut([108, 236], [119, 242], [123, 256], 3.4), cut([90, 338], [97, 319], [114, 308], 3.4)],
  [cut([104, 290], [106, 340], [138, 386], 6), cut([124, 384], [124, 352], [140, 330], 5)],
]
const both = parts => [0, 1].map(i => parts.map(part => part[i]).join(''))

/** The outline of a line through `points` that is twice `half` wide, with round ends. */
function band(points, half) {
  const ways = points.slice(1).map((p, i) => Math.atan2(p[1] - points[i][1], p[0] - points[i][0]))
  const beside = (p, a) => [p[0] + half * Math.cos(a), p[1] + half * Math.sin(a)]
  const end = (p, a) => [1, 2, 3, 4, 5].map(i => beside(p, a + (Math.PI * i) / 6))
  const along = turn => points.map((p, i) => beside(p, ways[Math.min(i, ways.length - 1)] + turn))
  return [...along(-Math.PI / 2), ...end(points.at(-1), ways.at(-1) - Math.PI / 2), ...along(Math.PI / 2).toReversed(), ...end(points[0], ways[0] + Math.PI / 2)]
}

/** An outline `far` outside of another one that runs against the clock, with round corners. */
function outside(points, far) {
  return points.flatMap((p, i) => {
    const [a, b] = [points.at(i - 1), points[(i + 1) % points.length]]
    const from = Math.atan2(p[1] - a[1], p[0] - a[0]) + Math.PI / 2
    const by = Math.atan2(b[1] - p[1], b[0] - p[0]) + Math.PI / 2 - from
    const turn = Math.atan2(Math.sin(by), Math.cos(by))
    return (turn < 0 ? [0, 1, 2, 3, 4, 5] : [0, 5]).map(k => [p[0] + far * Math.cos(from + (turn * k) / 5), p[1] + far * Math.sin(from + (turn * k) / 5)])
  })
}

// ---------------------------------------------------------------- a finger

/**
 * One finger when it is `open` from 0 to 1. First its end turns over the fold, away from the cursor, and gets short to the eye until it points at us.
 * Then we see it from its other side, and the hand spreads. `side` says which side we see in the middle.
 */
function finger({ fold, tip, from, to }, open, side) {
  const middle = between(from, to, 0.46)
  const spread = ease(Math.max(0, open * 2 - 1))
  const base = between(tip, from, spread)
  const joint = between(fold, middle, spread)
  const folded = Math.atan2(fold[1] - tip[1], fold[0] - tip[0])
  const angle = mix(folded, Math.atan2(to[1] - from[1], to[0] - from[0]), spread)
  const seen = -Math.cos(Math.PI * open)
  const long = seen < 0 ? Math.hypot(fold[0] - tip[0], fold[1] - tip[1]) : Math.hypot(to[0] - middle[0], to[1] - middle[1])
  const d = [Math.cos(angle) * side, Math.sin(angle) * side]
  const k = Math.abs(seen)
  const reach = k * long
  const thick = fold[2]
  const thin = mix(thick, tip[2], k)
  // a point `s` along the finger and `m` across it
  const place = (s, m) => [joint[0] + d[0] * s - d[1] * m, joint[1] + d[1] * s + d[0] * m]
  const turn = Math.acos((thick - tip[2]) / long)
  const round = (s, r, a) => say(place(s + r * Math.cos(a), r * Math.sin(a)))
  // the same outline as points, `more` further out
  const arc = (s, r, a, b, more) => Array.from({ length: 8 }, (_, i) => mix(a, b, i / 7)).map(a => place(s + (r + more) * Math.cos(a), (r + more) * Math.sin(a)))
  const points = more => [...arc(reach, thin, turn, -turn, more), ...arc(0, thick, 2 * Math.PI - turn, turn, more)]
  const shape = `M${round(0, thick, turn)}L${round(reach, thin, turn)}A${n(thin)} ${n(thin)} 0 0 0 ${round(reach, thin, -turn)}L${round(0, thick, -turn)}A${thick} ${thick} 0 1 0 ${round(0, thick, turn)}Z`
  // the lines get short with the finger, and at last small
  const small = Math.min(1, k * 2)
  const line = (s, bend, wide, w) => cut(place(s * k, -wide * small), place((s + bend) * k, 0), place(s * k, wide * small), w * k)
  const q = thin * 0.6
  const [end, start, top] = [long + thin * 0.38, long - thin * 0.35, long - thin * 0.97]
  const p = (s, m) => say(place(s * k, m * small))
  const nail = `M${p(end, -q)}L${p(start, -q)}C${p(top, -q)} ${p(top, q)} ${p(start, q)}L${p(end, q)}L${p(start + 1, q - 3.7)}C${p(top + 6.4, q - 4.6)} ${p(top + 6.4, 4.6 - q)} ${p(start + 1, 3.7 - q)}Z`
  const back = nail + line(2, -7, thick * 0.62, 4.2) + line(12, -5, thick * 0.42, 3.4)
  const inside = line(-3, 5, thick * 0.6, 3.6) + line(7, 5, thick * 0.5, 3) + line(long * 0.62, 5, thin * 0.6, 3.6)
  const wide = mix(36, thick * 2 - 1, spread)
  return { shape, points, back: `M${say(base)}L${say(joint)}`, wide: n(wide), arm: band([base, joint], wide / 2), skin: side < 0 ? back : inside }
}

// ---------------------------------------------------------------- the picture

const STEPS = 5 // pictures of a finger until it points at us, and as many after that
const SOFT = '.4 0 .3 1'
const run = (what, times, values, more = '') => `<animate attributeName="${what}" dur="${LONG}s" repeatCount="indefinite" keyTimes="${times.map(time => +(time / LONG).toFixed(4)).join(';')}" values="${values.join(';')}"${more}/>`
const spline = count => ` calcMode="spline" keySplines="${Array(count).fill(SOFT).join(';')}"`

/** The hand. `id` stands before the names of its parts, since the moving picture has the still one in it too. */
function hand(works, id) {
  const path = (name, [closed, open]) =>
    `<path id="${id}${name}" d="${closed}"${works ? `>${run('d', [0, OPENS, OPENS + TAKES, CLOSES, CLOSES + TAKES, LONG], [closed, closed, open, open, closed, closed], spline(5))}</path>` : '/>'}`
  const use = (name, more = '', inside = '') => `<use href="#${id}${name}"${more}${inside ? `>${inside}</use>` : '/>'}`
  const each = make => FINGERS.map((_, i) => make(i)).join('')

  const tracks = FINGERS.map((bones, i) => {
    const late = i * 0.035
    const half = TAKES / 2
    const frames = []
    for (const side of [-1, 1]) for (let step = 0; step <= STEPS; step++) {
      const x = (side < 0 ? 0 : 0.5) + (step / STEPS) * 0.5
      frames.push({ x, ...finger(bones, side < 0 ? Math.min(x, 0.4999) : Math.max(x, 0.5001), side) })
    }
    const opens = frames.map(({ x }, k) => OPENS + late + x * TAKES + (k === STEPS + 1 ? 0.001 : 0))
    const closes = frames.map(({ x }, k) => CLOSES + late + (1 - x) * TAKES + (k === STEPS ? 0.001 : 0))
    return {
      times: [0, ...opens, ...closes.toReversed(), LONG],
      of: name => [frames[0], ...frames, ...frames.toReversed(), frames[0]].map(frame => frame[name]),
      over: [0, OPENS + late + half, CLOSES + late + half],
    }
  })
  const moving = (name, i, more = '') => {
    const { times, of } = tracks[i]
    return `<path d="${of(name)[0]}"${more}${works ? `>${run('d', times, of(name))}${name === 'back' ? run('stroke-width', times, of('wide')) : ''}</path>` : '/>'}`
  }
  /** What is there only while the hand is closed (`over` the cursor), or only while it is open (under it). */
  const during = (closed, times, inside) => (works ? `<g visibility="${closed ? 'visible' : 'hidden'}">${run('visibility', times, closed ? ['visible', 'hidden', 'visible'] : ['hidden', 'visible', 'hidden'], ' calcMode="discrete"')}${inside}</g>` : closed ? inside : '')

  const whole = [0, OPENS + TAKES / 2, CLOSES + TAKES / 2]
  const times = WAY.map(([time]) => time)
  const travel = (type, values) => works ? `<animateTransform attributeName="transform" type="${type}" dur="${LONG}s" repeatCount="indefinite" keyTimes="${times.map(time => +(time / LONG).toFixed(4)).join(';')}" values="${values.join(';')}"${spline(WAY.length - 1)}/>` : ''
  // Its lines stay as thick as they are, also when it is small. The held cursor needs them only behind the hand.
  const lines = (color, free, held) => {
    const [first, last] = [WAY[1][0], WAY.at(-2)[0]]
    const track = [[0, held], [first, held], [first + 0.1, free], ...WAY.slice(2, -2).map(([time, , , size]) => [time, free / size]), [last - 0.1, free], [last, held], [LONG, held]]
    return use('c', ` class="${color}" stroke-width="${held}"`, works ? run('stroke-width', track.map(([time]) => time), track.map(([, width]) => n(width))) : '')
  }
  const cursor = inside => `<g transform="translate(150 36)">${travel('translate', WAY.map(([, x, y]) => `${x} ${y}`))}<g>${travel('scale', WAY.map(([, , , size]) => size))}${inside}</g></g>`

  return `<defs>${path('p', PALM)}${path('t', THUMB)}${path('s', both(SKIN))}${path('u', [NAIL, both(THUMB_SKIN)].reduce((a, b) => a.map((v, i) => v + b[i])))}<path id="${id}c" d="${CURSOR}"/>` +
    `${each(i => moving('shape', i, ` id="${id}f${i}"`))}${each(i => moving('back', i, ` id="${id}b${i}" stroke-width="${tracks[i].of('wide')[0]}"`))}</defs>` +
    `<g class="b" stroke-width="${EDGE}">${use('p')}${use('t')}${each(i => use(`f${i}`))}</g>${cursor(lines('b', LINE + EDGE, LINE + EDGE) + lines('a', LINE, LINE))}` +
    `<g class="a">${each(i => use(`b${i}`))}${use('p')}</g><g class="b">${use('s')}</g>` +
    during(false, whole, `<g class="a">${use('t')}</g><g class="b">${use('u')}</g>`) +
    each(i => during(false, tracks[i].over, `<g class="a">${use(`f${i}`)}</g>${works ? skin(i, 1) : ''}`)) +
    cursor(lines('b', LINE + EDGE, 0) + lines('a', LINE, 0) + use('c', ' class="b"')) +
    during(true, whole, `<path class="b" style="fill:none" stroke-width="22" d="${THUMB_TOP[0]}">${works ? run('d', [0, OPENS, OPENS + TAKES, CLOSES, CLOSES + TAKES, LONG], [0, 0, 1, 1, 0, 0].map(k => THUMB_TOP[k]), spline(5)) : ''}</path><g class="a">${use('t')}</g><g class="b">${use('u')}</g>`) +
    each(i => during(true, tracks[i].over, `<g class="b" stroke-width="${GAP}">${use(`f${i}`)}</g>`)) +
    each(i => during(true, tracks[i].over, `<g class="a">${use(`f${i}`)}</g>${skin(i, -1)}`))

  /** The nail and the folds of the outside (-1), or the lines of the inside (1). */
  function skin(i, side) {
    const { times, of } = tracks[i]
    const half = STEPS + 2
    const values = of('skin')
    const other = side < 0 ? values[half - 1] : values[half]
    const shown = values.map((value, k) => ((k < half || k >= values.length - half) === side < 0 ? value : other))
    return `<path class="b" d="${shown[0]}">${works ? run('d', times, shown) : ''}</path>`
  }
}

// ---------------------------------------------------------------- the files

const colors = (ink, cream) => `.a{fill:${ink};stroke:${ink}}.b{fill:${cream};stroke:${cream}}`
// Ink on cream, and cream on ink in a dark app. The edge keeps it clear where the app and the picture do not agree.
const BOTH = `${colors(INK, CREAM)}@media(prefers-color-scheme:dark){${colors(CREAM, INK)}}`
const svg = (box, style, inside) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}" role="img" aria-label="A hand that grips a cursor" stroke-width="0" stroke-linejoin="round" stroke-linecap="round"><style>${style}</style>${inside}</svg>`
const WHOLE = '-16 -12 540 540'
const rests = svg(WHOLE, BOTH, hand(false, ''))
// Who wants no motion sees it at rest.
const works = svg(WHOLE, `${BOTH}.rests{display:none}@media(prefers-reduced-motion:reduce){.rests{display:inline}.moves{display:none}}`, `<g class="rests">${hand(false, 'r')}</g><g class="moves">${hand(true, 'm')}</g>`)
writeFileSync(at('hooks/hand.ts'), `// Made by scripts/hand.mjs.\nexport const RESTS = '${rests}'\nexport const WORKS = '${works}'\n`)
writeFileSync(at('assets/banner.svg'), `${rests}\n`)
writeFileSync(at('assets/logo.svg'), `${svg('46 -12 416 540', colors(INK, CREAM), hand(false, ''))}\n`)

/** The points of a path of M, L, H, V, C, Q and Z, one list for each part of it. */
function flat(path) {
  const parts = []
  let p
  for (const [, sign, rest] of path.matchAll(/([MLHVCQZ])([^MLHVCQZ]*)/g)) {
    const v = rest.match(/-?[\d.]+/g)?.map(Number) ?? []
    if (sign === 'M') parts.push([])
    if (sign === 'Z') continue
    const goal = sign === 'H' ? [v[0], p[1]] : sign === 'V' ? [p[0], v[0]] : v.slice(-2)
    const steps = { C: 7, Q: 5 }[sign] ?? 1
    const from = p
    for (let i = 1; i <= steps; i++) {
      const [t, u] = [i / steps, 1 - i / steps]
      const on = k => sign === 'C' ? u ** 3 * from[k] + 3 * u * u * t * v[k] + 3 * u * t * t * v[k + 2] + t ** 3 * v[k + 4] : sign === 'Q' ? u * u * from[k] + 2 * u * t * v[k] + t * t * v[k + 2] : goal[k]
      parts.at(-1).push([on(0), on(1)])
    }
    p = goal
  }
  return parts
}

// For the live view, which moves the hand itself (src/view/hand.rs): outlines that are laid on each other, in the order of this list. All numbers have two
// bytes. Of each outline: who it belongs to (0 to 3: a finger, 4: the hand, 5: the cursor), whether it is laid on (1) or cut out (0), when it is there (0: always,
// 1: while its part is more closed than open, 2: while it is more open), the number of its pictures and of its points, and of each point ten times x and y.
const PICTURES = 5 // for each half of the way from closed to open
const half = later => Array.from({ length: PICTURES }, (_, i) => (later + i / (PICTURES - 1)) / 2)
const WHEN = [[...half(0), ...half(1)], half(0), half(1)]
const numbers = []
const add = (who, white, when, pictures) => numbers.push(who, white, when, pictures.length, pictures[0].length, ...pictures.flat(2).map(v => v * 10))
/** What turns from one path into another. */
const turns = (white, when, [closed, open]) => {
  const [a, b] = [flat(closed), flat(open)]
  a.forEach((points, i) => add(4, white, when, WHEN[when].map(x => points.map((p, j) => between(p, b[i][j], ease(x))))))
}
const fingers = (white, when, make) => FINGERS.forEach((bones, i) => {
  const pictures = WHEN[when].map((x, k) => {
    const later = when === 2 || k >= PICTURES
    return make(finger(bones, later ? Math.max(x, 0.5001) : Math.min(x, 0.4999), later ? 1 : -1))
  })
  pictures[0].forEach((_, part) => add(i, white, when, pictures.map(picture => picture[part])))
})
const cursor = flat(CURSOR)[0].map(p => [p[0] + WAY[0][1], p[1] + WAY[0][2]])
const thumb = when => {
  turns(1, when, THUMB)
  turns(0, when, NAIL)
  turns(0, when, both(THUMB_SKIN))
}
const front = when => {
  if (when === 1) fingers(0, when, now => [now.points(GAP / 2)])
  fingers(1, when, now => [now.points(0)])
  fingers(0, when, now => flat(now.skin))
}
add(5, 1, 0, [outside(cursor, LINE / 2)])
fingers(1, 0, now => [now.arm])
turns(1, 0, PALM)
turns(0, 0, both(SKIN))
thumb(2)
front(2)
add(5, 0, 0, [cursor])
add(4, 0, 1, WHEN[1].map(x => { const [a, b] = THUMB_TOP.map(path => flat(path)[0]); return band(a.map((p, i) => between(p, b[i], ease(x))), 11) }))
thumb(1)
front(1)
writeFileSync(at('src/view/hand.bin'), Buffer.from(Int16Array.from(numbers, Math.round).buffer))
