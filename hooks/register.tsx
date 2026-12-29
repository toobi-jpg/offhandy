import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

import type { OffhandyRun, OffhandyStep } from '../types'
import { callsOf, failureOf, secondsOf, textOf, windowOf } from './calls'
import { RESTS, WORKS } from './hand'

const runs = atom({ plugin: 'offhandy', key: 'runs' } as const, [])
const turn = atom({ plugin: 'offhandy', key: 'turn' } as const, 0)
const opened = atom({ plugin: 'offhandy', key: 'opened' } as const, [])

const LOOK = 250 // milliseconds between two looks at the running steps
const KEPT = 200 // calls

const MARK = { waits: '·', runs: '›', done: '✓', failed: '✗' } as const
const COLOR = { waits: 'inactive', runs: 'text', done: 'text', failed: 'error' } as const // no other colour than the red of a failure, as in the live view

/** The file in which the engine tells the state of each step while a call runs. It writes there only when the file exists. */
async function liveFile($: EngineInterface, name: string) {
  const home = (await $.env.get('OFFHANDY_HOME')) ?? `${await $.env.get('USERPROFILE')}/.offhandy`
  const session = [await $.session.id(), name.trim().toLowerCase()].filter(Boolean).join(' ')
  return `${home}/live/${session.replace(/[^\p{L}\p{N}-]/gu, '_')}.json`
}

/** What the closed line says: the step of this moment, and at the end what was done where. */
function summary(all: OffhandyRun[]) {
  const last = all.at(-1)!
  if (last.state === 'runs') return (last.steps.findLast(step => step.state === 'runs') ?? last.steps[0])?.text ?? last.where
  if (last.state === 'failed') return (last.failure ?? 'It did not work').slice(0, 160)
  const count = all.reduce((sum, run) => sum + run.steps.length, 0)
  const places = [...new Set(all.map(run => run.where).filter(Boolean))].join(', ')
  return `${count} ${count === 1 ? 'step' : 'steps'}${places && ` in ${places}`}`
}

export const register: Register = on => {
  on('prompt.submit', async ($, e, next) => {
    await update($, turn, number => (number ?? 0) + 1)
    return next(e)
  })

  on('tool.call', async ($, e, next) => {
    const calls = callsOf(String(e.tool), e)
    const id = e.tool_use_id
    if (calls.length === 0 || id === undefined) return next(e)

    const change = (to: (run: OffhandyRun) => OffhandyRun) => update($, runs, all => (all ?? []).map(run => (run.id === id ? to(run) : run)))
    const startedAt = await $.clock.now()
    const steps = calls.flatMap(call => call.steps).map((text): OffhandyStep => ({ text, state: 'waits' }))
    const run: OffhandyRun = { id, turn: await read($, turn), where: calls[0]!.where, steps, startedAt, seconds: 0, state: 'runs' }
    await update($, runs, all => [...(all ?? []), run].slice(-KEPT))

    const file = await liveFile($, calls[0]!.name)
    await $.fs.write(file, '[]').catch(() => undefined)
    const look = async () => {
      const now = await $.clock.now()
      const news: OffhandyStep[] = await $.fs.read(file).then(JSON.parse).catch(() => [])
      await change(run => ({ ...run, seconds: (now - startedAt) / 1000, steps: news.length > 0 ? news : run.steps }))
    }
    const timer = $.clock.every(LOOK, () => void look())
    let failure: string | undefined = 'It was stopped'
    let where = run.where
    try {
      const answer = await next(e)
      const text = answer.deny ?? answer.text ?? textOf(answer.result)
      where = windowOf(text) ?? where
      failure = failureOf(text) ?? (answer.deny !== undefined || answer.isError === true ? text.trim().split('\n').at(-1) : undefined)
      return answer
    } finally {
      timer.cancel()
      await look()
      await $.fs.remove(file).catch(() => undefined)
      await change(run => ({
        ...run,
        where,
        ...(failure === undefined ? { state: 'done', steps: run.steps.map(step => ({ ...step, state: 'done' })) } : { state: 'failed', failure }),
      }))
    }
  })

  // One line stands for all calls after a prompt, where the last of them is. It opens to the steps.
  on('ui.render', { component: 'ToolUse' }, async ($, e, next) => {
    const { tool, input, isRunning, isErrored, output, tool_use_id: id } = e.props
    const calls = callsOf(tool, input)
    if (calls.length === 0) return next(e)
    const { Box, Button, Text } = $.ui.resolve(e)
    const known = await read($, runs)
    const mine = known.find(run => run.id === id)
    const all = mine ? known.filter(run => run.turn === mine.turn) : [fromBefore()]
    if (all.at(-1)!.id !== id) return <Box />

    // a call from before this mod was there
    function fromBefore(): OffhandyRun {
      const text = textOf(output)
      const failure = failureOf(text)
      const state = isRunning ? 'runs' : isErrored || failure ? 'failed' : 'done'
      const steps = calls.flatMap(call => call.steps).map((text): OffhandyStep => ({ text, state: state === 'done' ? 'done' : 'waits' }))
      return { id, turn: -1, where: windowOf(text) ?? calls[0]!.where, steps, startedAt: 0, seconds: secondsOf(text), state, ...(failure && { failure }) }
    }

    const { state } = all.at(-1)!
    const key = mine?.turn ?? -1
    const isOpen = (await read($, opened)).includes(key)
    const seconds = all.reduce((sum, run) => sum + run.seconds, 0)
    const text = summary(all)
    const { Svg } = e.surface === 'terminal' ? {} : $.ui.resolve(e)
    return (
      <Box flexDirection="column">
        <Button
          key={`offhandy-${id}`}
          plain
          label={`Offhandy: ${text}`}
          onPress={() => update($, opened, keys => (keys?.includes(key) ? keys.filter(other => other !== key) : [...(keys ?? []), key]))}
        >
          <Box gap="sm" alignItems="center">
            {Svg ? <Svg source={state === 'runs' ? WORKS : RESTS} width={36} height={18} alt="" /> : <Text color={COLOR[state]}>{MARK[state]}</Text>}
            <Text weight="semibold">Offhandy</Text>
            {state === 'failed' ? <Text color="error">{text}</Text> : <Text dimColor>{text}</Text>}
            <Text dimColor tabular>{seconds > 0 ? `${seconds.toFixed(1)} s` : ''}</Text>
          </Box>
        </Button>
        {isOpen ? (
          <Box flexDirection="column" paddingLeft="lg">
            {all.flatMap(run => run.steps).map(step => (
              <Text dimColor>
                <Text color={COLOR[step.state]}>{MARK[step.state]}</Text> {step.text}
              </Text>
            ))}
          </Box>
        ) : null}
      </Box>
    )
  })

  // the text that the command printed is for the model
  on('ui.render', { component: 'ToolResult' }, async ($, e, next) => {
    const isMine = (await read($, runs)).some(run => run.id === e.props.tool_use_id)
    if (!isMine) return next(e)
    const { Box } = $.ui.resolve(e)
    return <Box />
  })

  // a group of calls would hide the line
  on('ui.render', { component: 'ToolGroup' }, ($, e, next) =>
    next(e.props.calls.some(call => callsOf(call.tool, call.input).length > 0) ? { ...e, props: { ...e.props, isExpanded: true } } : e),
  )
}
