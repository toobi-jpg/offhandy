"""Does Offhandy learn? It gets each desktop job of the benchmark three times: with an empty folder, then with other data and with what the first run has left behind,
and at last with that data and an empty folder again. So the second and the third run differ only in what Offhandy knows.
  python again.py --out FILE [--tasks X,Y] [--first 1] [--vms 7777,7778]
Each run gives one line, as in run.py. "known" is true for the second one. --first is the repeat whose data the first run gets; the others get those of the next one."""
import argparse, json, pathlib, queue, threading, tomllib
import run


def three(vm, task, tool, options):
    """The three runs of one job, in one VM and without another job between them."""
    kept = {key: value for key, value in tool.items() if key != 'fresh'}
    for name, tool, repeat in ('first', tool, options.first), ('second', kept, options.first + 1), ('control', tool, options.first + 1):
        row = {'tool': 'offhandy', 'version': tool['version'], 'task': task['name'], 'run': name, 'known': name == 'second', 'repeat': repeat, 'port': vm.port}
        try: row |= vm.one(name, tool, task, repeat, False, options.out.with_suffix(''))
        except (run.Harness, OSError, ValueError, KeyError) as problem: row['harness'] = f'{type(problem).__name__}: {problem}'
        with run.lock, options.out.open('a', encoding='utf-8') as file: file.write(json.dumps(row) + '\n')
        print(row['task'], name, {key: row[key] for key in ('done', 'calls', 'seconds', 'cost', 'harness', 'why') if key in row}, flush=True)
        if 'harness' in row: return  # without a first run the others say nothing


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--out', type=pathlib.Path, required=True); parser.add_argument('--tasks'); parser.add_argument('--first', type=int, default=1); parser.add_argument('--vms', default=str(run.vmrun.PORT))
    options = parser.parse_args(); vms = [run.VM(int(port)) for port in options.vms.split(',')]
    tool = tomllib.loads((run.HERE / 'tools' / 'offhandy.toml').read_text('utf-8')) | {'skill': '', 'guide': '-'}
    for vm in vms: vm.begin([tool], None)
    options.out.with_suffix('').mkdir(parents=True, exist_ok=True); jobs = queue.SimpleQueue()
    for task in vms[0].tasks('list'):
        if task['name'] in options.tasks.split(',') if options.tasks else task['kind'] == 'desktop': jobs.put(task)

    def work(vm):
        while True:
            try: task = jobs.get_nowait()
            except queue.Empty: return
            three(vm, task, tool, options)
    threads = [threading.Thread(target=work, args=(vm,)) for vm in vms]
    for thread in threads: thread.start()
    for thread in threads: thread.join()
    rows = [json.loads(line) for line in options.out.read_text('utf-8').splitlines()]
    for name in ('first', 'second', 'control'):
        runs = [r for r in rows if r['run'] == name and 'harness' not in r]
        if runs: print(f'{name}: {sum(r["done"] for r in runs)} of {len(runs)} done, {sum(r["calls"] for r in runs) / len(runs):.1f} calls and {sum(r["seconds"] for r in runs) / len(runs):.0f} s for a job')


if __name__ == '__main__': main()
