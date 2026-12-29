// Draws the hand of Offhandy, which types and moves a mouse that nobody sees, for all the places that show it: node scripts/hand.mjs
// Its outlines and joints are in hand.json. The fingertips are placed, and the joints follow them.
import { readFileSync, writeFileSync } from 'node:fs'

const at = path => new URL(`../${path}`, import.meta.url)
const D = JSON.parse(readFileSync(at('scripts/hand.json'), 'utf8'))
const FINGERS = ['index', 'mid', 'ring', 'pinky']
const LONG = 7.2 // seconds
const DESK = 850
const WRIST = [360, 740]
const CREAM = '#f2edd5'
const DARK = '#1e1c20'

const ease = x => ((x = Math.min(1, Math.max(0, x))), x * x * x * (x * (6 * x - 15) + 10))
const sub = (a, b) => [a[0] - b[0], a[1] - b[1]]
const angle = v => Math.atan2(v[1], v[0])
const wrap = a => Math.atan2(Math.sin(a), Math.cos(a))
const turn = (p, middle, a) => {
  const [x, y] = sub(p, middle)
  return [middle[0] + x * Math.cos(a) - y * Math.sin(a), middle[1] + x * Math.sin(a) + y * Math.cos(a)]
}

// The far fingers sit a little further out, as the eye sees them.
for (const [finger, [x, y, k]] of Object.entries({ index: [82, -30, 1.04], mid: [14, -4, 0.95] })) {
  const c = [...D.bones[finger][1]]
  const move = p => [c[0] + (p[0] - c[0]) * k + x, c[1] + (p[1] - c[1]) * k + y, p[2]]
  D.bones[finger] = D.bones[finger].map(move)
  for (const part of [...D.big, ...D.small]) if (part.b === finger) part.p = part.p.map(move)
}

// How much each point follows the knuckle and the joint after it: by its place along the finger.
for (const part of [...D.big, ...D.small]) {
  const bones = D.bones[part.b]
  if (bones.length === 0) continue
  part.follows = part.p.map(p => {
    let [near, along, before, joints] = [Infinity, 0, 0, []]
    for (let i = 1; i < bones.length; i++) {
      const [v, w] = [sub(bones[i], bones[i - 1]), sub(p, bones[i - 1])]
      const length = Math.hypot(...v)
      const t = Math.min(1, Math.max(0, (w[0] * v[0] + w[1] * v[1]) / length ** 2))
      const far = Math.hypot(w[0] - v[0] * t, w[1] - v[1] * t)
      if (far < near) [near, along] = [far, before + t * length]
      joints.push((before += length))
    }
    return [70, 46].map((soft, i) => ease((along - joints[i] + soft) / 2 / soft))
  })
}

// Time and finger of each key, the clicks, and the way of the mouse: time, sideways, away from the user.
const KEYS = [[0.3, 1], [0.46, 0], [0.6, 2], [0.76, 0], [0.9, 3], [1.02, 1], [1.32, 0], [1.46, 2], [1.58, 1], [1.74, 0], [1.98, 3], [2.1, 2], [2.24, 1], [2.38, 0], [2.66, 1], [2.8, 0]]
const CLICKS = [4.62, 5.62, 5.8]
const WAY = [[0, 0, 0], [0.55, 14, 0], [1.2, 6, 0], [1.9, 26, 0], [2.85, 20, 0], [3.45, 70, 0], [3.75, 70, 0], [4.35, 190, -46], [4.8, 190, -46], [5.4, -10, 26], [5.9, -10, 26], [6.35, 80, -10], [6.55, 80, -10], [7.2, 0, 0]]
const way = (t, k) => {
  const i = Math.max(1, WAY.findIndex(([time]) => t <= time))
  const [a, b] = [WAY[i - 1], WAY[i]]
  return a[k] + (b[k] - a[k]) * ease((t - a[0]) / (b[0] - a[0]))
}
/** A finger goes up in the time from `start` to `top`, and down until 0. */
const lift = (t, start, top) => (t < -start || t > 0 ? 0 : t < -top ? ease((t + start) / (start - top)) : 1 - ease((t + top) / top))

function pose(time) {
  const t = ((time % LONG) + LONG) % LONG
  const mouse = ease((t - 3) / 0.55) * (1 - ease((t - 6.5) / 0.6))
  const hop = [2.95, 6.5].reduce((sum, start) => sum + 34 * Math.sin(Math.PI * Math.min(1, Math.max(0, (t - start) / 0.65))), 0)
  const mix = (keys, mouses) => keys + (mouses - keys) * mouse
  let lean = mix(25, 17) - (way(Math.min(LONG, t + 0.03), 1) - way(Math.max(0, t - 0.03), 1)) * 0.1
  let down = mix(-58, -22) - hop
  const tips = [[1165, 1230, 66], [1010, 1085, 62], [890, 935, 26], [775, 802, 6]].map(([key, on, high]) => [mix(key, on), DESK - mix(0, high) - hop * 0.9])
  for (const [when, finger] of KEYS) {
    const up = lift(t - when, 0.17, 0.07)
    const hit = Math.max(0, 1 - Math.abs(t - when - 0.02) / 0.1)
    tips[finger] = [tips[finger][0] + 10 * up, tips[finger][1] - [78, 72, 46, 54][finger] * up]
    down += 7 * hit
    lean += 0.7 * hit
  }
  for (const when of CLICKS) tips[0][1] += (t >= when ? 12 * (1 - ease((t - when) / 0.14)) : 0) - 40 * lift(t - when, 0.12, 0.04)
  return { lean: (lean * Math.PI) / 180, x: way(t, 1), y: way(t, 2), down, tips }
}

/** The turns of the knuckle and of the joint after it that bring the fingertip to its place. */
function bend(finger, { lean, down, tips }) {
  const [, knuckle, joint, , tip] = D.bones[finger]
  const v = sub(turn(sub(tips[FINGERS.indexOf(finger)], [0, down]), WRIST, -lean), knuckle)
  const [a, b] = [Math.hypot(...sub(joint, knuckle)), Math.hypot(...sub(tip, joint))]
  const far = Math.min(a + b - 2, Math.max(Math.abs(a - b) + 2, Math.hypot(...v)))
  const first = angle(v) - Math.acos((a * a + far * far - b * b) / 2 / a / far)
  const second = angle([far * Math.cos(angle(v)) - a * Math.cos(first), far * Math.sin(angle(v)) - a * Math.sin(first)])
  const one = wrap(first - angle(sub(joint, knuckle)))
  return [one, wrap(second - angle(sub(tip, joint)) - one)]
}

/** The points of all parts at a time. `sway` says how far the hand moves with its mouse. */
function drawn(parts, time, sway = 1) {
  const [now, before] = [pose(time), pose(time - 0.035)]
  const bends = Object.fromEntries(FINGERS.map(finger => [finger, bend(finger, now)]))
  const deep = 1 + now.y * 0.0007
  return parts.map(({ b, p, follows }) => {
    const { lean, down } = b === 'cuff' ? { lean: before.lean, down: before.down * 0.6 + now.down * 0.4 } : now
    return p.map((point, i) => {
      let q = point
      if (follows) {
        q = turn(q, D.bones[b][2], bends[b][1] * follows[i][1])
        q = turn(q, D.bones[b][1], bends[b][0] * follows[i][0])
      }
      q = turn(q, WRIST, lean)
      return [(q[0] - 700) * deep + 700 + now.x * sway, (q[1] + down - DESK) * deep + DESK + now.y * sway]
    })
  })
}

// ---------------------------------------------------------------- SVG

/** Soft curves through the points, and corners where the knife turned. A small hand is as good with straight lines on a coarser grid. */
function path(points, part, small) {
  if (small) return `M${points.map(p => `${Math.round(p[0] / 4)} ${Math.round(p[1] / 4)}`).join(' ')}z`
  const say = p => `${Math.round(p[0])} ${Math.round(p[1])}`
  const middle = (a, b) => [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
  const last = points.length - 1
  return `M${say(middle(points[last], points[0]))}${points.map((p, i) => {
    const next = say(middle(p, points[i === last ? 0 : i + 1]))
    return part.p[i][2] ? `L${say(p)} ${next}` : `Q${say(p)} ${next}`
  }).join('')}z`
}

/**
 * The hand as SVG, with the cuts as holes. It moves when `rate`, the pictures in a second, is given. Who wants no motion sees it at rest.
 * `edge` is an outline around all of it, which also shows through the cuts.
 */
function hand(parts, { fill, edge = '', rate = 0, small = false }) {
  const count = Math.round(LONG * rate)
  const one = (name, pictures) => {
    const shapes = parts.map((part, i) => {
      const values = pictures.map(points => path(points[i], part, small))
      const move = values.length > 1 ? `><animate attributeName="d" dur="${LONG}s" repeatCount="indefinite" values="${values.join(';')}"/></path>` : '/>'
      return `<path id="${name}${i}" d="${values[0]}"${move}`
    })
    const uses = (wanted, color) => parts.map((part, i) => (wanted(part) ? `<use href="#${name}${i}"${color(part)}/>` : '')).join('')
    const area = 'x="0" y="0" width="1600" height="1200"'
    return `<g class="${name}"><defs>${shapes.join('')}</defs>${edge && `<g ${edge}>${uses(part => part.w, () => '')}</g>`}` +
      `<mask id="${name}" maskUnits="userSpaceOnUse" ${area}>${uses(() => true, part => ` fill="${part.w ? '#fff' : '#000'}"`)}</mask><rect ${area} ${fill} mask="url(#${name})"/></g>`
  }
  const picture = time => drawn(parts, time, small ? 0.5 : 1)
  const rests = one('rests', [picture(0)])
  if (!rate) return rests
  const moves = one('moves', Array.from({ length: count + 1 }, (_, i) => picture((i / count) * LONG)))
  return `<style>.rests{display:none}@media(prefers-reduced-motion:reduce){.rests{display:inline}.moves{display:none}}</style>${rests}${moves}`
}

// ---------------------------------------------------------------- the files

const SMALL = [170, 350, 1230, 600]
/** The logo: the hand in ink, with a wide edge of cream around it. So it is clear on a light page and on a dark one. */
const logo = (parts, box, { edge, rate, small }) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box.join(' ')}" role="img" aria-label="A hand that types and moves a mouse">${hand(parts, { fill: `fill="${DARK}"`, edge: `fill="${CREAM}" stroke="${CREAM}" stroke-width="${edge}" stroke-linejoin="round"`, rate, small })}</svg>`
const mark = rate => logo(D.small, SMALL.map(v => v / 4), { edge: 16, rate, small: true })
writeFileSync(at('hooks/hand.ts'), `// Made by scripts/hand.mjs.\nexport const RESTS = '${mark(0)}'\nexport const WORKS = '${mark(10)}'\n`)

writeFileSync(at('assets/banner.svg'), `${logo(D.big, [-60, 370, 1520, 620], { edge: 44, rate: 10 })}\n`)
writeFileSync(at('assets/logo.svg'), `${logo(D.big, [170, 455, 1060, 485], { edge: 44, rate: 0 })}\n`)

// For the live view, which moves the hand itself (src/view/hand.rs). All numbers have two bytes. First the joints: of each finger its knuckle, the
// joint after it and its tip. Then of each part: which finger it is (4: none, 5: the sleeve), whether it is the hand (1) or a cut in it (0), the number
// of its points, and of each point x, y and how much it follows the knuckle and the joint, in thousandths.
const numbers = FINGERS.flatMap(finger => [1, 2, 4].flatMap(i => D.bones[finger][i].slice(0, 2)))
for (const { b, w, p, follows } of D.big) {
  numbers.push([...FINGERS, 'palm', 'cuff'].indexOf(b), w, p.length, ...p.flatMap(([x, y], i) => [x, y, ...(follows?.[i] ?? [0, 0]).map(part => part * 1000)]))
}
// The cursor: the paper that the hand is cut out of, and the hand on it, in the same way without fingers.
const cursor = [...D.pointer.ground.map(([, points]) => [2, points]), ...D.pointer.hand].flatMap(([white, points]) => [white, points.length, ...points.flat()])
for (const [file, all] of Object.entries({ 'src/view/hand.bin': numbers, 'src/view/pointer.bin': cursor })) {
  writeFileSync(at(file), Buffer.from(Int16Array.from(all, Math.round).buffer))
}
