# SPDX-License-Identifier: GPL-3.0-only
"""Warm starts on a dedicated, unoccluded Xvfb screen, 1200x800 at 100%."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

from Xlib import X, display
from Xlib.ext import xtest


def measure(binary, mode, count, markers):
    server = display.Display()
    root = server.screen().root
    if root.query_tree().children:
        raise RuntimeError('Use a dedicated empty Xvfb display')

    def move(x, y):
        xtest.fake_input(server, X.MotionNotify, x=x, y=y)
        server.sync()

    def frame():
        # Read the screen, including the header, RGB editor and footer.
        pixels = root.get_image(0, 0, 1200, 800, X.ZPixmap, 0xffffffff).data
        return hashlib.sha256(pixels).hexdigest()

    def until(check):
        while time.monotonic() - start < 10:
            if check():
                return round((time.monotonic()-start)*1000, 3)
            time.sleep(.002)
        raise TimeoutError('No matching frame')

    results = []
    with tempfile.TemporaryDirectory() as folder:
        env = dict(os.environ, XDG_CONFIG_HOME=folder, SLINT_SCALE_FACTOR='1')
        if mode == 'no-bus':
            env['DBUS_SYSTEM_BUS_ADDRESS'] = 'unix:path=/nonexistent'
        if mode != 'fresh':
            path = Path(folder)/'lumalink/config.json'
            path.parent.mkdir()
            path.write_text(json.dumps(dict(version=5, config=dict(
                devices=[], groups=[], scenes=[], settings=dict(theme='system')))))
        for run in range(count+1):
            move(1210, 810)
            row = {}
            start = time.monotonic()
            command = [binary, '--budget-start'] if markers else [binary]
            with subprocess.Popen(command, env=env, stdout=subprocess.PIPE) as child:
                try:
                    row['map_ms'] = until(lambda: any(
                        w.get_attributes().map_state == X.IsViewable
                        for w in root.query_tree().children))
                    if not run:
                        time.sleep(.7)
                        main = frame()
                    row['main_ms'] = until(lambda: frame() == main)
                    move(708, 47)  # Zapisane, left of the language selector
                    xtest.fake_input(server, X.ButtonPress, 1)
                    xtest.fake_input(server, X.ButtonRelease, 1)
                    server.sync()
                    if not run:
                        time.sleep(.7)
                        settings = frame()
                        if settings == main:
                            raise RuntimeError('Saved device settings failed to open')
                    row['interactive_ms'] = until(lambda: frame() == settings)
                except TimeoutError as error:
                    if not run:
                        raise
                    row['failure'] = str(error)
                finally:
                    child.terminate()
                    output, _ = child.communicate()
                    if markers:
                        row['markers'] = json.loads(output)
            if run:
                results.append(row)
    server.close()
    return dict(mode=mode, main=main, settings=settings, samples=results,
                clock_resolution_s=time.get_clock_info('monotonic').resolution)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary')
    parser.add_argument('output', type=Path)
    parser.add_argument('--runs', type=int, default=30)
    parser.add_argument('--markers', action='store_true', help='Requires the budget feature')
    options = parser.parse_args()
    with options.output.open('x') as out:
        json.dump([measure(options.binary, m, options.runs, options.markers)
                   for m in ['fresh', 'known', 'no-bus']], out)
