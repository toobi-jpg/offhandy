"""Time, turns, tool calls, failed calls, tokens and cost of one run, read from its Claude Code transcript.
  python metrics.py TRANSCRIPT.jsonl...     one line of JSON for each
The same rules for both kinds of transcript, so that their numbers can be compared: what `claude -p --output-format stream-json` printed,
and what a sub-agent left behind (agent-*.jsonl)."""
import datetime, json, sys

OWN = {'ToolSearch', 'SubagentHandback', 'StructuredOutput'}  # calls of Claude Code itself: they load a tool, or hand in the last words of a sub-agent
# Dollars per million tokens, as Claude Code 2.1.354 counts them: new, written to the cache for 5 minutes and for an hour, read from it, answered
PRICES = {'claude-sonnet-5-6': (2, 2.5, 4, 0.1, 10)}


def price(tokens, models):
    """What the answers of a sub-agent cost, whose transcript names only the tokens."""
    if len(models) != 1 or not models <= PRICES.keys(): return None
    kept = lambda t: t.get('cache_creation') or {'ephemeral_5m_input_tokens': t.get('cache_creation_input_tokens') or 0}
    parts = [(t['input_tokens'], kept(t).get('ephemeral_5m_input_tokens', 0), kept(t).get('ephemeral_1h_input_tokens', 0), t.get('cache_read_input_tokens') or 0, t['output_tokens']) for t in tokens]
    return round(sum(count * dollars for part in parts for count, dollars in zip(part, PRICES[min(models)])) / 1e6, 6)


def metrics(lines):
    begin = end = result = version = None
    stream, usage, calls, failed, models, words = False, {}, {}, set(), set(), ''
    for row in map(json.loads, filter(str.strip, lines)):
        kind, message, when = row['type'], row.get('message') or {}, row.get('timestamp') or row.get('written_at')
        blocks = message['content'] if isinstance(message.get('content'), list) else []
        version = row.get('claude_code_version') or row.get('version') or version
        if kind == 'result': result = row
        elif not usage and (kind == 'user' or row.get('subtype') == 'init'): begin = when; stream |= kind != 'user'  # the moment when the model got the job
        if kind == 'user': failed |= {b['tool_use_id'] for b in blocks if b.get('type') == 'tool_result' and b.get('is_error')}
        if kind != 'assistant' or message.get('model') == '<synthetic>': continue  # synthetic: Claude Code itself writes there, about an API error
        if message['id'] not in usage: words = ''  # only its last answer says how the agent ended
        end = when; usage[message['id']] = message['usage']; models.add(message['model'])  # one answer has a line for each of its blocks
        for b in blocks:
            if b['type'] == 'text': words = b['text']
            elif b['type'] == 'tool_use' and b['name'] in OWN: words = str(b['input'].get('message', ''))
            elif b['type'] == 'tool_use': calls[b['id']] = b['name']
    # A stream knows the length of an answer only at its end, in the result line, and a run that was stopped has none. A transcript of a sub-agent has no such line, but the right numbers in each answer.
    tokens = [result['usage']] if result else [] if stream else list(usage.values())
    count = lambda *names: sum(t.get(name) or 0 for t in tokens for name in names) if tokens else None
    clock = lambda text: datetime.datetime.fromisoformat(text).timestamp()
    last = (words.strip().splitlines() or [''])[-1].strip(' *_.`')
    itself = result.get('subtype') == 'success' if result else not stream
    return {'seconds': round(clock(end) - clock(begin), 1) if end and begin else None, 'turns': len(usage), 'calls': len(calls), 'failed_calls': len(failed & set(calls)),
            'tokens_in': count('input_tokens', 'cache_creation_input_tokens'), 'tokens_cached': count('cache_read_input_tokens'), 'tokens_out': count('output_tokens'),
            'cost': result.get('total_cost_usd') if result else price(tokens, models) if tokens else None, 'said': last if itself and last in ('DONE', 'FAILED') else None, 'model': ' '.join(sorted(models)), 'claude_code': version,
            'answer': words if itself else '', 'tools': {name: list(calls.values()).count(name) for name in sorted(set(calls.values()))}}


if __name__ == '__main__':
    for path in sys.argv[1:]:
        with open(path, encoding='utf-8') as file: print(json.dumps({'file': path, **metrics(file)}))
