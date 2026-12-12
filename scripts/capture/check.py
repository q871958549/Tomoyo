"""Desktop end-to-end test. Run through run.sh, never on the user's display."""
import json
import os
from pathlib import Path
import shutil
import subprocess as sp
import sys
from time import monotonic, sleep

import gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk
from PIL import Image, ImageChops
from Xlib import display, X
from Xlib.protocol import request

BIN = Path(sys.argv[1])
HOME = Path.home()
if os.environ.get('TOMOYO_CAPTURE_TEST_DISPLAY') != os.environ.get('DISPLAY') or not os.getenv('DISPLAY'):
    raise RuntimeError('Start with scripts/capture/run.sh in the isolated display')
DESKTOP = display.Display()
SCREEN = DESKTOP.screen()
X0, Y0, W, H = 202, 150, 760, 560
SOCK = Path(os.environ['XDG_RUNTIME_DIR']) / 'tomoyo-ipc.sock'
LOG = Path(os.environ['TOMOYO_DATA_DIR']) / 'logs/capture_scroll.log'


def x(*args):
    return sp.check_output(['xdotool', *map(str, args)], text=True, stderr=sp.DEVNULL).strip()


def until(fn, timeout=6):
    deadline = monotonic() + timeout
    while monotonic() < deadline:
        result = fn()
        if result:
            return result
        sleep(.05)
    raise TimeoutError(fn)


def window(*args):
    try:
        for wid in x('search', '--onlyvisible', *args).splitlines():
            geometry = dict(line.split('=') for line in x('getwindowgeometry', '--shell', wid).splitlines())
            if int(geometry['WIDTH']) > 300:
                return int(wid), int(geometry['X']), int(geometry['Y'])
    except sp.CalledProcessError:
        pass


def read(x0=X0, y0=Y0, w=W, h=H):
    raw = SCREEN.root.get_image(x0, y0, w, h, X.ZPixmap, 0xffffffff)
    return Image.frombytes('RGB', (w, h), raw.data, 'raw', 'BGRX')


def loaded(first):
    # Wait for all visible IntersectionObserver updates and the browser paint.
    strip = read(X0+500, Y0+88, 1, 401)
    return all(strip.getpixel((0, n*80)) == (37, ((first+n)*71+43) % 256, 126)
               for n in range(6))


def scroll_offset():
    # The first colour change in the left margin gives the exact rendered
    # offset, even mid-animation. Stay clear of the selection border.
    strip = read(X0+6, Y0+48+6, 1, 81)
    for n in range(20):
        if strip.getpixel((0, 0)) == ((n*71+43) % 256, 102, 143):
            for height in range(1, 81):
                if strip.getpixel((0, height)) != strip.getpixel((0, 0)):
                    return n*80 + 80 - height - 6
    return None


def ready():
    return scroll_offset() == 0 and loaded(0)


def at_end():
    return scroll_offset() == 1120 and loaded(14)


def wheel_once(previous):
    # A busy renderer can queue several wheel events and paint a full-page
    # jump. Wait for this step to settle before sending another.
    x('click', 5)
    deadline = monotonic() + 6
    last, changed = previous, monotonic()
    while monotonic() < deadline:
        current = scroll_offset()
        if current != last:
            last, changed = current, monotonic()
        elif current is not None and current > previous and monotonic() - changed >= .25:
            return current
        sleep(.04)
    raise TimeoutError(f'Wheel stalled at {previous}, last rendered offset {last}')


def reference():
    # Twenty numbered cards plus a single header and footer.
    image = Image.new('RGB', (W, 48 + 20*80 + 32))
    first_page = read()
    image.paste(first_page, (0, 0))
    for key, offset in [('1', 480), ('2', 960), ('3', 1120)]:
        x('key', key)
        until(lambda: scroll_offset() == offset and loaded(offset//80))
        image.paste(read().crop((0, 48, W, H)), (0, 48 + offset))
    assert at_end()
    for n in range(20):
        tone = (n*71+43) % 256
        assert image.getpixel((6, 88+n*80)) == (tone, 102, 143)
        assert image.getpixel((500, 88+n*80)) == (37, tone, 126)
    image.save(HOME / 'reference.png')
    return image, first_page


def process_ready(cap):
    while Gtk.events_pending():
        Gtk.main_iteration_do(False)
    return cap.poll() is not None


def verify(kind, expected):
    pix = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_image()
    assert pix, 'clipboard image missing'
    mode = 'RGBA' if pix.get_has_alpha() else 'RGB'
    actual = Image.frombytes(mode, (pix.get_width(), pix.get_height()),
                             bytes(pix.get_pixels()), 'raw', mode, pix.get_rowstride()).convert('RGB')
    actual.save(HOME / f'{kind}.png')
    assert actual.size == expected.size, (kind, actual.size, expected.size)
    # Normalize just the CSS hover colour. Any other pixel mismatch fails,
    # including a one-pixel drift or an unloaded grey thumbnail.
    red, green, blue = ImageChops.difference(actual, Image.new('RGB', actual.size, '#d4ebff')).split()
    distance = ImageChops.lighter(red, ImageChops.lighter(green, blue))
    actual.paste('white', mask=distance.point(lambda value: 255 if value == 0 else 0))
    mismatch = ImageChops.difference(expected, actual).getbbox()
    assert mismatch is None, (kind, mismatch)
    print(kind, actual.size, 'all 20 cards, lazy content and fixed bars matched')


def capture(kind, browser, expected, first_page):
    # Build fresh, unloaded cards in this tab. A browser reload can leave
    # the previous page visible while the capture overlay is starting.
    x('mousemove', 40, 50, 'windowfocus', browser, 'key', 'r')
    until(lambda: ready() and ImageChops.difference(first_page, read()).getbbox() is None)
    print(kind, 'first page matched')
    # Every export must actually acquire the clipboard, even if the previous
    # case produced exactly the same picture.
    selection = DESKTOP.intern_atom('CLIPBOARD')
    request.SetSelectionOwner(display=DESKTOP.display, window=X.NONE, selection=selection, time=X.CurrentTime)
    DESKTOP.sync()
    assert not DESKTOP.get_selection_owner(selection)
    cap = sp.Popen([BIN/'tomoyo-capture', '--scroll'])
    try:
        overlay, _, _ = until(lambda: window('--pid', cap.pid))
        x('windowfocus', overlay)
        sleep(.2)
        x('mousemove', X0, Y0, 'mousedown', 1, 'sleep', .08,
          'mousemove', X0+W, Y0+H, 'sleep', .18, 'mouseup', 1)
        _, hx, hy = until(lambda: window('--name', '^Tomoyo 长截图$'))
        x('windowfocus', browser)
        until(ready)
        if os.getenv('KEEP_CAPTURE_TEST'):
            read(0, 0, 1280, 900).save(HOME/'hud.png')
        if kind == 'resume':
            # Undo a good step, jump out of overlap, then return and continue.
            x('windowfocus', browser, 'key', 'j')
            sleep(.45)
            x('mousemove', hx+358, hy+20, 'click', 1)
            sleep(.25)
            for key in ('0', '3', 'j', 'k'):
                x('windowfocus', browser, 'key', key)
                sleep(.45)
        if kind in ('auto', 'text', 'translate'):
            x('mousemove', hx+272, hy+20, 'click', 1)
        else:
            x('mousemove', X0+330, Y0+160)
            sleep(.27)
            x('mousemove', X0+330, Y0+245)
            sleep(.3)
            offsets = []
            offset = scroll_offset()
            assert offset is not None
            for _ in range(40):
                if offset == 1120:
                    break
                offset = wheel_once(offset)
                offsets.append(offset)
            print(kind, 'wheel offsets', offsets)
        until(at_end, 20)
        sleep(.55)
        button = {'text': 444, 'translate': 487}.get(kind, 570)
        x('mousemove', hx+button, hy+22, 'click', 1)
        until(lambda: process_ready(cap), 25)
        assert cap.wait(timeout=5) == 0
        sleep(.2)
        if kind in ('text', 'translate'):
            recognized = json.loads((LOG.parent/'last_ocr.json').read_text())['text'].strip()
            assert 'Alpine' in recognized and 'Forest' in recognized, recognized[:160]
            if kind == 'text':
                assert Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_text() == recognized
            else:
                assert json.loads((LOG.parent/'last_translate_req.json').read_text())['text'] == recognized
                until(lambda: window('--name', 'Tomoyo 多源翻译'))
            print(kind, 'OCR handoff matched', len(recognized), 'characters')
        else:
            verify(kind, expected)
    except Exception:
        read(0, 0, 1280, 900).save(HOME/'failure.png')
        print(kind, 'rendered offset', scroll_offset(), 'pointer', x('getmouselocation'))
        if LOG.exists():
            print(LOG.read_text()[-2000:])
        raise
    finally:
        if cap.poll() is None:
            cap.terminate()
            cap.wait(timeout=5)
        if LOG.exists():
            print(LOG.read_text().splitlines()[-1])


def main():
    chrome = os.getenv('CHROME_BIN') or shutil.which('google-chrome') or shutil.which('google-chrome-stable')
    if not chrome:
        raise RuntimeError('Set CHROME_BIN to a Google Chrome executable')
    print(sp.check_output([chrome, '--version'], text=True).strip())
    x('mousemove', 40, 50)
    app = sp.Popen([BIN/'tomoyo', '--silent'])
    browser = sp.Popen([chrome, '--ozone-platform=x11', '--disable-gpu', '--password-store=basic',
                        '--window-position=0,0', '--window-size=1280,900',
                        '--disable-features=Translate', '--disable-background-networking',
                        '--no-first-run', '--no-default-browser-check', '--force-device-scale-factor=1',
                        '--user-data-dir=' + str(HOME/'profile'), '--kiosk',
                        Path(__file__).with_name('scroll.html').as_uri()], stderr=(HOME/'chrome.log').open('w'))
    try:
        until(SOCK.exists)
        until(ready, 30)
        wid, _, _ = until(lambda: window('--name', 'Tomoyo capture fixture'))
        x('windowfocus', wid)
        if os.getenv('CAPTURE_LATENCY'):
            from latency import measure
            measure(BIN/'tomoyo-capture', x, window, until)
            return
        expected, first_page = reference()
        cases = os.getenv('CAPTURE_CASES', 'manual auto resume').split()
        assert cases and set(cases) <= {'manual', 'auto', 'resume', 'text', 'translate'}
        for kind in cases:
            capture(kind, wid, expected, first_page)
    except Exception:
        if not (HOME/'failure.png').exists():
            read(0, 0, 1280, 900).save(HOME/'failure.png')
        if os.getenv('CAPTURE_FAILURE_DIR'):
            out = Path(os.environ['CAPTURE_FAILURE_DIR'])
            out.mkdir(parents=True, exist_ok=True)
            for name in ('failure', 'reference', 'manual', 'auto', 'resume'):
                path = HOME/f'{name}.png'
                if path.is_file():
                    shutil.copyfile(path, out/path.name)
        print((HOME/'chrome.log').read_text()[-600:])
        raise
    finally:
        for process in (browser, app):
            process.terminate()
            process.wait(timeout=5)


if __name__ == '__main__':
    main()
