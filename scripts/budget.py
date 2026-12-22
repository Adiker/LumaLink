# SPDX-License-Identifier: GPL-3.0-only
"""External Slint release driver. A physical lamp requires explicit opt-in."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import uuid

from measure_gui import sample

clock = time.monotonic


def setup(folder, args):
    env = dict(os.environ, SLINT_SCALE_FACTOR=str(args.scale), BUDGET_COUNT=str(args.count),
               BUDGET_FAULT=args.case, BUDGET_CONFIG=str(folder / 'config.json'))
    env.pop('BUDGET_OA21', None)
    if args.case == 'portal':
        env['DBUS_SESSION_BUS_ADDRESS'] = 'unix:path=/nonexistent'
    if args.oa21:
        device, = json.loads(args.oa21.read_text())['config']['devices']
        if device['last_ble_name'].split() != ['MELK-OA21', 'A1']:
            raise ValueError('Expected saved MELK-OA21 A1')
        env['BUDGET_OA21'] = json.dumps(device['binding'])
        devices = [device]
    else:
        env['DBUS_SYSTEM_BUS_ADDRESS'] = 'unix:path=/nonexistent'
        devices = [dict(id=str(uuid.UUID(int=i+1)), alias=f'Lamp {i}', last_ble_name=f'MELK-X{i}',
                        binding=dict(adapter='sim', peripheral=str(i))) for i in range(args.count)]
    scenes = []
    for i, red in enumerate([20, 200]):
        look = dict(power=True, brightness=40, mode=dict(Rgb=dict(red=red, green=96, blue=255-red)))
        scenes.append(dict(id=str(uuid.UUID(int=i+100)), name=f'Scene {i}', entries=[
            [dict(device=d['id'], output='Main'), look] for d in devices]))
    config = dict(settings=dict(theme='dark'), devices=devices, groups=[], scenes=scenes if devices else [])
    Path(env['BUDGET_CONFIG']).write_text(json.dumps(dict(version=4, config=config)))
    return env


def send(child, action):
    print(action, file=child.stdin, flush=True)


def state(child):
    send(child, 'stat')
    return json.loads(child.stdout.readline())


def snapshot(child):
    cpu, memory = sample(child)
    row = [round(cpu, 6), *[round(v, 5) for v in memory]]
    if os.name == 'posix':
        proc = Path('/proc') / str(child.pid)
        threads = list((proc / 'task').iterdir())
        voluntary = 0
        for thread in threads:
            try:
                status = (thread / 'status').read_text()
                voluntary += int(status.split('\nvoluntary_ctxt_switches:')[1].split()[0])
            except FileNotFoundError:
                pass
        row.extend([len(list((proc / 'fd').iterdir())), len(threads), voluntary])
    return row


def wait_until(target):
    time.sleep(max(0, target-clock()))


def workload(case, n):
    if case == 'U':
        for cycle in range(5):
            t = cycle*60
            for i in range(200):
                yield t+i/20, f'rgb {i}'
            for i in range(200):
                yield t+10+i/20, f'light {20+abs(i%100-50)}'
            for i in range(10):
                yield t+20+i, f'effect {10+3*(i%2)}'
            yield t+30, 'scene 0'
            yield t+35, 'scene 1'
            yield t+40, 'home'
    elif case == 'D':
        for t in range(0, 1800, 30):
            yield t, f'connect {n}'
            yield t+4, 'scene 0'
            yield t+9, 'scene 1'
            yield t+14, 'stop'
            yield t+18, 'home'
    elif case in ('adapter', 'empty', 'portal'):
        yield 0, 'scan'
    elif case == 'loss':
        yield 0, 'scene 0'
    elif case == 'timeout':
        yield 0, f'connect {n}'


def measure(child, args, data):
    case, n = args.case, args.count
    started = clock()
    time.sleep(1)
    first = state(child)
    data['initial'] = first
    if (first['width'], first['height']) != (1200*args.scale, 800*args.scale):
        raise ValueError('Unexpected physical window size')
    if args.scan_delay:
        wait_until(started+args.scan_delay)
    if case not in ('adapter', 'empty', 'portal'):
        send(child, 'scan')
        for _ in range(180):
            time.sleep(.1)
            info = state(child)
            if info['scans'] and info['idle']:
                break
        data['scan'] = info
        if info['devices'] != n:
            raise RuntimeError('Unexpected device count')
        if n and case not in ('D', 'timeout'):
            send(child, f'connect {n}')
            for _ in range(200):
                time.sleep(.1)
                info = state(child)
                if info['ready'] and info['workers'] == n:
                    break
                if info['idle'] and info['attempts']:
                    break
            data['connection'] = info
            if not info['ready']:
                raise RuntimeError('Connection failed')
    if args.minimized:
        send(child, 'min')
    wait_until(started+args.warmup)
    data['before'] = state(child)
    if args.minimized and not data['before']['min']:
        raise RuntimeError('Window did not minimize')
    if (case in ('I', 'U', 'loss') and n and not data['before']['ready']):
        raise RuntimeError('Disconnected in warmup')
    if case == 'U' and args.oa21:
        data['power_requested'] = True
        send(child, 'power 1')
        time.sleep(.3)
    duration = args.seconds or (1800 if case == 'D' else 300)
    actions = iter(workload(case, n))
    tick, command = next(actions, (float('inf'), None))
    late = 0
    count = 0
    begin = clock()
    for second in range(duration+1):
        while tick < second:
            wait_until(begin+tick)
            late = max(late, clock()-begin-tick)
            send(child, command)
            count += 1
            tick, command = next(actions, (float('inf'), None))
        wait_until(begin+second)
        data['samples'].append([round(clock()-begin, 6), *snapshot(child)])
        if case == 'D' and second%30 in (8, 13, 25):
            data['checkpoints'][second] = state(child)
        if case == 'U' and second%60 == 45:
            data['checkpoints'][second] = state(child)
            if not data['checkpoints'][second]['ready']:
                raise RuntimeError('Disconnected in U')
    data.update(after=state(child), events=count, max_lag_s=round(late, 6))
    if n and case in ('I', 'U') and not data['after']['ready']:
        raise RuntimeError('Lost session')
    if case == 'D' and not args.seconds and data['after']['writes'] != 360*n:
        raise RuntimeError('Missing scene writes')
    if case == 'U' and not args.seconds and data['after']['writes'] < 2000*n:
        raise RuntimeError('Insufficient completed writes')


def run(args):
    with tempfile.TemporaryDirectory() as folder:
        env = setup(Path(folder), args)
        data = dict(case=args.case, count=args.count, scale=args.scale, hardware=bool(args.oa21),
                    minimized=args.minimized, warmup=args.warmup, scan_delay=args.scan_delay, samples=[], checkpoints={})
        cpu = time.process_time()
        with args.output.open('x') as out, subprocess.Popen(
                [args.binary, '--budget'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                text=True, encoding='utf-8') as child:
            try:
                measure(child, args, data)
            except Exception as exc:
                data['failure'] = str(exc)
                raise
            finally:
                try:
                    if data.get('power_requested') and child.poll() is None and state(child)['ready']:
                        send(child, 'power 0')
                        time.sleep(.5)
                        data['off'] = state(child)
                    child.stdin.close()
                    child.wait(10)
                finally:
                    if child.poll() is None:
                        child.kill()
                        child.wait()
                    data['exit'] = child.returncode
                    data['observer_cpu_s'] = round(time.process_time()-cpu, 6)
                    json.dump(data, out, ensure_ascii=True)
                    print(args.output, data.get('failure', 'done'), data.get('after'), flush=True)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary')
    p.add_argument('output', type=Path)
    p.add_argument('case', choices=['I', 'U', 'D', 'empty', 'adapter', 'portal', 'loss', 'timeout'])
    p.add_argument('count', type=int, choices=[0, 1, 2, 4, 8])
    p.add_argument('--oa21', type=Path, help='Opt in to physical BLE via a single saved OA21 config')
    p.add_argument('--scale', type=float, default=1)
    p.add_argument('--minimized', action='store_true')
    p.add_argument('--warmup', type=int, default=60)
    p.add_argument('--scan-delay', type=int, default=0,
                   help='Delay the scan within the warmup on an unstable physical link')
    p.add_argument('--seconds', type=int, help='Short diagnostic run, not acceptance')
    args = p.parse_args()
    if args.scan_delay and (not args.oa21 or not 0 <= args.scan_delay < args.warmup):
        p.error('Only use scan delay within the physical warmup')
    if args.oa21 and (args.count != 1 or args.case not in ('I', 'U')):
        p.error('Hardware supports only I1 or U1')
    run(args)
