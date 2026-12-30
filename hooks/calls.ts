// Reads from a tool call what Offhandy is asked to do. The rules are those of src/engine/args.rs.

export type Call = { where: string; steps: string[]; name: string }

/** The steps with the largest number of values, and how the chat says them. */
const STEPS: Record<string, [number, (a: string, b: string) => string]> = {
  list: [1, a => (a ? `Look for ${a}` : 'Read the controls')],
  read: [1, a => (a ? `Read ${a}` : 'Read the text')],
  look: [0, () => 'Take a picture'],
  click: [1, a => `Click ${a}`],
  tap: [1, a => `Click ${a}`],
  right: [1, a => `Right-click ${a}`],
  double: [1, a => `Double-click ${a}`],
  hover: [1, a => `Rest on ${a}`],
  drag: [2, (a, b) => `Drag ${a} → ${b}`],
  scroll: [2, (a, b) => `Scroll ${b ? `${a} → ${b}` : a}`],
  set: [2, (a, b) => `Set ${a} → ${b}`],
  type: [2, (a, b) => `Type in ${a} → ${b}`],
  enter: [2, (a, b) => `Type in ${a} → ${b}`],
  key: [2, (a, b) => `Press ${b} in ${a}`],
  size: [1, a => `Set the window → ${a}`],
  front: [0, () => 'Bring the window to the front'],
  clipboard: [1, a => (a ? 'Put a text into the clipboard' : 'Read the clipboard')],
  save: [1, () => 'Save the page as a file'],
  wait: [2, a => `Wait for ${good(a)}`],
  gone: [2, a => `Wait for the end of ${good(a)}`],
  open: [1, a => `Open ${address(a)}`],
  new: [1, a => `Open ${address(a)}`],
  back: [0, () => 'Go back'],
  forward: [0, () => 'Go forward'],
  reload: [0, () => 'Load the page again'],
  tab: [1, a => `Go to the tab ${a}`],
  start: [1, a => `Start ${file(a)}`],
  'sign-in': [1, a => `Sign in at ${address(a)}`],
  note: [1, () => 'Save a note'],
  fault: [1, () => 'Save a fault'],
  close: [0, () => 'Close the window'],
  every: [2, a => `Look again every ${a} s`],
  where: [1, () => ''],
  done: [0, () => ''],
}

const good = (texts: string) =>
  texts.split('|').map(text => text.trim()).filter(text => text && !text.startsWith('!')).join(' or ')
const address = (url: string) => url.replace(/^https?:\/\//, '').replace(/[?#].*$/, '').replace(/\/$/, '')
const file = (path: string) => path.split(/[\\/]/).pop() || path
const cut = (text: string) => {
  const line = text.replace(/\s+/g, ' ').trim()
  return line.length > 90 ? `${line.slice(0, 89)}…` : line
}

/** The words of one run. Undefined for what is no work in a window, as `offhandy config`. */
function call(words: readonly string[]): Call | undefined {
  const rest = [...words]
  let name = ''
  if (rest[0] === '--as') {
    name = rest[1] ?? ''
    rest.splice(0, 2)
  }
  const isStep = (word: string | undefined) => word?.startsWith('--') === true && word.slice(2).split('=')[0]! in STEPS
  const window = rest[0] !== undefined && !rest[0].startsWith('--') ? rest.shift()! : ''
  if (['config', 'doctor', 'mcp', 'help'].includes(window) || (rest.length > 0 && window !== 'hands' && !isStep(rest[0]))) {
    return undefined
  }
  const steps: string[] = []
  let where = window
  while (rest.length > 0) {
    const word = rest.shift()!
    if (!isStep(word)) continue
    const [step, inline] = [word.slice(2).split('=')[0]!, word.includes('=') ? word.slice(word.indexOf('=') + 1) : undefined]
    const [most, say] = STEPS[step]!
    const values = inline === undefined ? [] : [inline]
    while (values.length < most && rest.length > 0 && !isStep(rest[0])) values.push(rest.shift()!)
    const [a = '', b = ''] = values
    if (step === 'start') where = file(a).replace(/\.\w{2,4}$/, '')
    if (step === 'open' || step === 'new') where = address(a).split('/')[0]!
    const text = cut(say(a, b))
    if (text) steps.push(text)
  }
  if (window === '' && steps.length === 0) steps.push('Look which windows are open')
  return { where: where === 'hands' ? 'your mouse and keyboard' : where === 'page' ? 'the website' : cut(where), steps, name }
}

/** The commands of a shell line, each as its words. Good enough for Bash and PowerShell. */
function commands(line: string): string[][] {
  const all: string[][] = [[]]
  let word: string | undefined
  let quote = ''
  let isTarget = false // the word after > or <
  const end = () => {
    if (word !== undefined && !isTarget) all[all.length - 1]!.push(word)
    if (word !== undefined) isTarget = false
    word = undefined
  }
  for (let i = 0; i < line.length; i += 1) {
    const c = line[i]!
    const next = line[i + 1] ?? ''
    if (quote) {
      if (c === quote && quote === "'" && next === "'") word += line[(i += 1)]!
      else if (c === quote) quote = ''
      else if (quote === '"' && ((c === '\\' && '"\\$`'.includes(next)) || (c === '`' && '"$`'.includes(next)))) word += line[(i += 1)] ?? ''
      else word += c
    } else if (c === '"' || c === "'") {
      quote = c
      word ??= ''
    } else if (c === '<' && next === '<') {
      break // what follows is a text
    } else if (c === '>' || c === '<') {
      if (word !== undefined && /^\d$/.test(word)) word = undefined
      end()
      isTarget = true
      if (next === '&') i += 1
      if (next === '>') i += 1
    } else if (';|&\n()'.includes(c)) {
      end()
      if (all[all.length - 1]!.length > 0) all.push([])
      if (c === '|' && next === '|') {
        all[all.length - 1] = ['||'] // no program: what follows is only another try of the same
        i += 1
      }
    } else if (/\s/.test(c) || (c === '\\' && next === '\n') || (c === '`' && next === '\n')) {
      if (c !== ' ' && next === '\n') i += 1
      end()
    } else {
      word = (word ?? '') + (c === '\\' && /[\s"'$&|;()\\]/.test(next) ? line[(i += 1)] : c)
    }
  }
  end()
  return all
}

const IS_OFFHANDY = /(^|[\\/])offhandy(\.exe)?$/i

export function callsOf(tool: string, input: unknown): Call[] {
  const { command, args } = (input ?? {}) as { command?: unknown; args?: unknown }
  if (/^mcp__.*offhandy/i.test(tool)) {
    const words = Array.isArray(args) ? args.map(String) : []
    return [call(words)].filter(found => found !== undefined)
  }
  if (!['Bash', 'PowerShell'].includes(tool) || typeof command !== 'string' || !/offhandy/i.test(command)) return []
  return commands(command)
    .map(words => words.slice(words.findIndex(word => !/^\w+=/.test(word)) >>> 0)) // variables come before the program
    .filter(words => IS_OFFHANDY.test(words[0] ?? ''))
    .map(words => call(words.slice(1)))
    .filter(found => found !== undefined)
}

/** All the text in the result of a tool. */
export function textOf(output: unknown): string {
  if (typeof output === 'string') return output
  if (Array.isArray(output)) return output.map(textOf).join('\n')
  if (output === null || typeof output !== 'object') return ''
  const { stdout, stderr, text, content, result } = output as Record<string, unknown>
  return [stdout, stderr, text, content, result].map(textOf).filter(Boolean).join('\n')
}

/** The name of the window that `--start` opened. */
export const windowOf = (text: string) => /WINDOW for later runs: "([^"]+)/.exec(text)?.[1]
/** Offhandy has done nothing yet, because the user is to choose first where it works. */
export const asksOf = (text: string) => /^ASK THE USER FIRST/m.test(text)
export const failureOf = (text: string) => /^(?:FAILED|REFUSED): .*$/m.exec(text)?.[0]
