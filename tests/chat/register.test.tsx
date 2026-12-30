import { expect, mock, test } from 'claude-code/testing'

const COMMAND = 'offhandy "Calculator" --click "Seven" --look'
const OUT = 'clicked\n2 steps in 0.8 s'
const BAR = {
  plugin: 'offhandy', component: 'AbovePrompt', requestId: 'band', surface: 'desktop',
  props: { hasSurvey: false, isCollapsed: false, isWorking: true, maxRows: 20, bodyColumns: 100, scroll: { offset: 0, bodyRows: 19 }, view: {} },
} as const
const MOVES = /<animate /
const END = { answer: '', durationMs: 1, isAborted: false, turnId: 't', reason: 'answer' } as const

test('one bar above the prompt follows the steps of all calls, and opens to them', async ($, on) => {
  const clock = mock.clock(on)
  mock.env(on, { USERPROFILE: 'C:/u' })
  on('session.id', () => ({ value: 's1' }))
  on('prompt.submit', (_, e) => ({ text: e.text }))
  on('turn.complete', () => ({ text: '' }))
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
  const bar = await $.ui.mount(BAR)
  expect(await bar.find({ type: 'Text', text: /^Calculator: Look at the window$/ })).toBeDefined()
  expect(await bar.find({ type: 'Text', text: /1\.0 s/ })).toBeDefined()
  expect((await bar.find({ type: 'Svg' }))!.props.source).toMatch(MOVES)
  expect(await bar.find({ type: 'Text', text: /Click "Seven"/ })).toBeUndefined()
  // in a narrow terminal only the step gets shorter, not the name and the time
  expect((await bar.findAll({ type: 'Box' })).filter(box => box.props.flexShrink === 0).length).toBe(2)

  finish()
  await first
  expect(changed.map(line => line.replaceAll('\\', '/'))).toEqual(['wrote C:/u/.offhandy/live/s1.json', 'removed C:/u/.offhandy/live/s1.json'])
  expect(await bar.find({ type: 'Text', text: /^2 steps in Calculator$/ })).toBeDefined()
  expect((await bar.find({ type: 'Svg' }))!.props.source).not.toMatch(MOVES)

  // the next call goes on in the same bar
  out = 'Exit code 1\nFAILED: the user is typing in this program'
  const second = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'two' })
  await clock.advance(1000)
  finish()
  await second
  // the agent may still try another way: no red before the turn is over
  expect(await bar.find({ type: 'Text', text: /FAILED/ })).toBeUndefined()
  expect(await bar.find({ type: 'Text', text: /^4 steps in Calculator$/ })).toBeDefined()
  await $.turn.complete(END)
  expect((await bar.find({ type: 'Text', text: /^FAILED: the user is typing/ }))!.props.color).toBe('error')
  await bar.press({ key: 'offhandy' })
  expect((await bar.findAll({ type: 'Text', text: /Click "Seven"/ })).length).toBe(2)
  expect((await bar.findAll({ type: 'Text', text: /^Calculator$/ })).length).toBe(1)
  await bar.press({ key: 'offhandy' })
  expect(await bar.find({ type: 'Text', text: /Click "Seven"/ })).toBeUndefined()

  // a failure that the agent got over stays a quiet line without its reason, also after the turn
  steps[0]!.state = 'failed'
  const third = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'three' })
  await clock.advance(1000)
  finish()
  await third
  out = OUT
  const fourth = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'four' })
  await clock.advance(1000)
  finish()
  await fourth
  await $.turn.complete(END)
  await bar.press({ key: 'offhandy' })
  expect(await bar.find({ type: 'Text', text: /^✗ Click "Seven"$/ })).toBeDefined()
  expect(await bar.find({ type: 'Text', text: /FAILED/ })).toBeUndefined()
  expect((await bar.findAll({ type: 'Text' })).filter(text => text.props.color === 'error')).toEqual([])
  expect(await bar.find({ type: 'Text', text: /^8 steps in Calculator$/ })).toBeDefined()

  // a question before the job is no work
  out = 'ASK THE USER FIRST: nothing was done yet'
  const asked = $.tool.call({ tool: 'Bash', command: COMMAND, tool_use_id: 'five' })
  await clock.advance(1000)
  finish()
  await asked
  expect(await bar.find({ type: 'Text', text: /^8 steps in Calculator$/ })).toBeDefined()

  // the bar is about the last prompt only
  await $.prompt.submit({ text: 'an agent has ended', wait: false, origin: { kind: 'task-notification' } })
  expect(await bar.find({ type: 'Text', text: /Offhandy/ })).toBeDefined()
  await $.prompt.submit({ text: 'thanks', wait: false, origin: { kind: 'composer' } })
  expect(await bar.find({ type: 'Text', text: /Offhandy/ })).toBeUndefined()
  await bar.unmount()
})

test('the calls in the chat stay as Claude Code draws them', async ($, on) => {
  on('ui.render', ($, e) => {
    const { Text } = $.ui.resolve(e)
    return <Text>the call</Text>
  })
  const props = { tool_use_id: 'one', tool: 'Bash', input: { command: COMMAND }, isRunning: false, isErrored: false, isInterrupted: false }
  const call = await $.ui.mount({ plugin: 'offhandy', component: 'ToolUse', requestId: 'one', surface: 'desktop', props })
  expect(await call.find({ type: 'Text', text: /the call/ })).toBeDefined()
  await call.unmount()
})
