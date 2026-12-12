"""Measure virtual X11 input to the next redraw, not monitor presentation."""
from math import ceil
from statistics import median
import subprocess as sp
from time import monotonic, sleep

from Xlib import X, display
from Xlib.ext import damage, xtest


def measure(binary, x, window, until):
    connection = display.Display()
    connection.damage_query_version()
    overlay = sp.Popen([binary])
    try:
        wid, _, _ = until(lambda: window('--pid', overlay.pid))
        x('windowfocus', wid, 'mousemove', 320, 240)
        handle = connection.create_resource_object('window', wid)
        size = handle.get_geometry()
        print(f'X11 overlay {size.width}x{size.height}, timings end at the first damage notification')
        tag = handle.damage_create(damage.DamageReportRawRectangles)
        connection.sync()

        def changes():
            count = 0
            while connection.pending_events():
                event = connection.next_event()
                if getattr(event, 'damage', None) == tag:
                    count += 1
            return count

        def move(dx, y):
            xtest.fake_input(connection, X.MotionNotify, x=360+dx, y=y)
            connection.flush()

        for name, y in [('loupe', 210), ('selection', 620), ('annotation', 510)]:
            if name == 'selection':
                x('mousemove', 202, 150, 'mousedown', 1, 'sleep', .08, 'mousemove', 880, 560)
            if name == 'annotation':
                x('mousemove', 962, 710, 'mouseup', 1, 'sleep', .18, 'key', '1',
                  'mousemove', 280, 280, 'mousedown', 1, 'sleep', .06, 'mousemove', 580, 420)
            sleep(.35)
            changes()
            timings = []
            for n in range(24):
                start = monotonic()
                move(n*17, y)
                while not changes():
                    if monotonic() - start > 1:
                        raise TimeoutError(f'{name}: no redraw')
                    sleep(.0005)
                timings.append(1000 * (monotonic() - start))
                sleep(.025)
                changes()
            # Also exercise coalescing with 100 motion events at 5 ms intervals.
            start = monotonic()
            for n in range(100):
                move(n*4, y+10)
                sleep(max(0, start + (n+1)*.005 - monotonic()))
            elapsed = monotonic() - start
            sleep(.2)
            p95 = sorted(timings)[ceil(.95*len(timings))-1]
            print(f'{name}: input-to-damage median={median(timings):.2f}ms p95={p95:.2f}ms '
                  f'burst={100/elapsed:.1f}Hz damage_events={changes()}')
        x('mouseup', 1)
        connection.damage_destroy(tag)
        connection.sync()
    finally:
        overlay.terminate()
        overlay.wait(timeout=4)
        connection.close()
