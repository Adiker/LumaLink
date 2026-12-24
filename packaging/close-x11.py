# SPDX-License-Identifier: GPL-3.0-only
"""Send the window manager's normal close request on an isolated Xvfb."""
import sys
from Xlib import X, display, protocol

server = display.Display()
window = server.create_resource_object('window', int(sys.argv[1]))
if window.get_wm_name() != 'LumaLink':
    raise SystemExit('Unexpected test window')
if window.get_wm_class() is None or window.get_wm_class()[1] != "lumalink":
    raise SystemExit("WM_CLASS does not match lumalink.desktop")
delete = server.intern_atom('WM_DELETE_WINDOW')
if delete not in window.get_wm_protocols():
    raise SystemExit('Window does not support WM_DELETE_WINDOW')
window.send_event(protocol.event.ClientMessage(
    window=window, client_type=server.intern_atom('WM_PROTOCOLS'),
    data=(32, [delete, X.CurrentTime, 0, 0, 0])))
server.sync()
server.close()
