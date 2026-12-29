import { expect, mock, test } from 'claude-code/testing'

const COMMAND = 'offhandy "Calculator" --click "Seven" --look'
const OUT = 'clicked\n2 steps in 0.8 s'
const row = (id: string, props: object = {}) => ({
  plugin: 'offhandy', component: 'ToolUse', requestId: id, surface: 'desktop',
  props: { tool_use_id: id, tool: 'Bash', input: { command: COMMAND }, isRunning: false, isErrored: false, isInterrupted: false, ...props },
}) as const
const MOVES = /<animate /

test('one line follows the steps of all calls, and opens to them', async ($, on) => {
  const clock = mock.clock(on)
  mock.env(on, { USERPROFILE: 'C:/u' })
  on('session.id', () => ({ value: 's1' }))
  const steps = [{ text: 'Click "Seven"', state: 'done' }, { text: 'Look at the window', state: 'runs' }]
  on('fs.read', () => ({ value: JSON.stringify(steps) }))
  const changed: string[] = []
  on('fs.write', (_, e) => {
    changed.push(`wrote ${e.path}`)
    return { value: undefined }
  })
  on('fs.remove', (_, e) => {
    changed.push(`removed ${e.path}`)
    return { value: undefined }
  })
  let finish = () => {}
  let out = OUT
  on('tool.call', async () => {
    await new Promise<void>(done => (finish = done))
    return { result: { stdout: out, stderr: '', interrupted: false }, text: out }
  })

  const first = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'one' })
  await clock.advance(1000)
  const ui = await $.ui.mount(row('one', { isRunning: true }))
  expect(await ui.find({ type: 'Text', text: /^Look at the window$/ })).toBeDefined()
  expect(await ui.find({ type: 'Text', text: /1\.0 s/ })).toBeDefined()
  expect((await ui.find({ type: 'Svg' }))!.props.source).toMatch(MOVES)
  expect(await ui.find({ type: 'Text', text: /Click "Seven"/ })).toBeUndefined()

  finish()
  await first
  expect(changed.map(line => line.replaceAll('\\', '/'))).toEqual(['wrote C:/u/.offhandy/live/s1.json', 'removed C:/u/.offhandy/live/s1.json'])
  expect(await ui.find({ type: 'Text', text: /^2 steps in Calculator$/ })).toBeDefined()
  expect((await ui.find({ type: 'Svg' }))!.props.source).not.toMatch(MOVES)

  // the next call takes the line over
  out = 'Exit code 1\nFAILED: the user is typing in this program'
  const second = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'two' })
  await clock.advance(1000)
  const next = await $.ui.mount(row('two', { isRunning: true }))
  finish()
  await second
  expect(await ui.find({ type: 'Text' })).toBeUndefined()
  expect(await next.find({ type: 'Text', text: /^FAILED: the user is typing/ })).toBeDefined()
  await next.press({ key: 'offhandy-two' })
  expect((await next.findAll({ type: 'Text', text: /Click "Seven"/ })).length > 0).toBe(true)
  await next.press({ key: 'offhandy-two' })
  expect(await next.find({ type: 'Text', text: /Click "Seven"/ })).toBeUndefined()
  await ui.unmount()
  await next.unmount()
})

test('a call from before the mod has its line too, and other calls stay as they are', async ($, on) => {
  on('ui.render', ($, e) => {
    const { Text } = $.ui.resolve(e)
    return <Text>the call</Text>
  })
  const old = await $.ui.mount(row('old', { output: { stdout: OUT, stderr: '' } }))
  for (const text of [/^2 steps in Calculator$/, /0\.8 s/]) expect(await old.find({ type: 'Text', text })).toBeDefined()
  expect(await old.find({ type: 'Text', text: /the call/ })).toBeUndefined()
  await old.unmount()

  const other = await $.ui.mount(row('other', { input: { command: 'ls' } }))
  expect(await other.find({ type: 'Text', text: /the call/ })).toBeDefined()
  await other.unmount()
})
