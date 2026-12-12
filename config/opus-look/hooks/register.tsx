import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register } from 'claude-code'

// Anthropic palette (unofficial public sources agree on clay/book cloth/kraft/manilla).
const CLAY = '#D97757'
const KRAFT = '#D4A27F'

// A large pixel mascot, 5 rows tall like Antigravity's logo.
const LOGO = [
  '  ██████████  ',
  '  ██ ████ ██  ',
  '██████████████',
  '  ██████████  ',
  '   █ █  █ █   ',
]

/** Big Brain flag per Herdr terminal (same file ccstatusline reads). Absent = stock Claude look. */
const onAtom = atom({ plugin: 'opus-look', key: 'on' } as const, true)
let timer: { cancel: () => void } | undefined

async function bounded<T>($: EngineInterface, work: Promise<T>, fallback: T): Promise<T> {
  work.catch(() => undefined)
  const none = Symbol()
  const got = await Promise.race([work, $.clock.sleep(800).then(() => none)]).catch(() => none)
  return got === none ? fallback : (got as T)
}

async function refresh($: EngineInterface): Promise<void> {
  try {
    const home = await bounded($, Promise.resolve($.env.get('HOME')), undefined)
    const terminal = await bounded($, Promise.resolve($.env.get('HC_TERMINAL_ID')), undefined)
    if (!home || !terminal) return // not under Herdr: leave as is
    const isOn = await bounded($, Promise.resolve($.fs.exists(`${home}/.local/state/bigbrain-neon/bigbrain.${terminal}`)), true)
    if ((await read($, onAtom)) !== isOn) await update($, onAtom, () => isOn)
  } catch {}
}

function ensure($: EngineInterface): void {
  if (timer) return
  timer = $.clock.every(1000, () => { void refresh($) })
  void refresh($)
}

export const register: Register = on => {
  on('ui.render', { component: 'Welcome' }, async ($, e, next) => {
    ensure($)
    // Let the plugins beneath see the welcome too (ccstatusline reads the effort from it);
    // their answer is not drawn, this mod's own look is.
    const stock = await next(e)
    if (!(await read($, onAtom))) return stock
    const { Box, Text } = $.ui.resolve(e)

    return (
      <Box flexDirection="column">
        <Text>
          <Text color={CLAY} bold>◆ Opus</Text>
          <Text color={KRAFT}> · left hemisphere of Big Brain</Text>
        </Text>
        <Text color="#C2916E">reasoning · coding · writing</Text>
        <Text> </Text>
        <Box flexDirection="row">
          <Box flexDirection="column" marginRight={4}>
            {LOGO.map((row, i) => <Text key={String(i)} color={CLAY}>{row}</Text>)}
          </Box>
          <Box flexDirection="column">
            <Text color={CLAY} bold>Claude Code v{e.props.version}</Text>
            <Text color={KRAFT}>{e.props.model} · {e.props.plan}</Text>
            <Text color={KRAFT}>Opus (left hemisphere)</Text>
            <Text dimColor>{e.props.cwd}</Text>
          </Box>
        </Box>
      </Box>
    )
  })

}
