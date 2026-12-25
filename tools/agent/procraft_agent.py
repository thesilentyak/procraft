#!/usr/bin/env python3
"""The helper that links an AI agent (Claude Code, or anything that speaks MCP) to ProCraft.

The agent talks to it over stdin and stdout; ProCraft calls it over HTTP. docs/agent.md has the
contract, README.md beside this file how to set it up.

    procraft_agent.py                 MCP over stdio, for ProCraft on this computer
    procraft_agent.py --lan           the same, for ProCraft on a phone or tablet too
    procraft_agent.py serve           only the side ProCraft calls, in a terminal
    procraft_agent.py run file.json   send one script and print what it did
    procraft_agent.py new-code        make a new pairing code
"""

import argparse
import base64
import binascii
import collections
import hmac
import http.client
import http.server
import ipaddress
import json
import os
import secrets
import select
import socket
import socketserver
import sys
import threading
import time
import uuid
from pathlib import Path

VERSION = "1.0"
SERVER_NAME = "ProCraftAgent"
PORT = 8765
ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ"  # no 0 O 1 I L
CODE_LENGTH = 6
MAX_STEPS = 500
BIG_BODY = 64 * 1024 * 1024
SMALL_BODY = 1024 * 1024
MAX_SCRIPT = 1000 * 1000  # leaves room in a SMALL_BODY for what goes round it
WRONG_CODES = 5


def seconds(name, default):
    """A time that the tests shorten with an environment variable."""
    try:
        return float(os.environ.get("PROCRAFT_AGENT_" + name, default))
    except ValueError:
        return default


HOLD = seconds("HOLD", 20)  # how long /app/next waits for a script
PICKUP = seconds("PICKUP", 25)  # a script the app hasn't taken by then is withdrawn
GRACE = seconds("GRACE", 4)  # the same while the app has never called
ANSWER = seconds("ANSWER", 120)  # how long the app has to run a script
LOCKOUT = seconds("LOCKOUT", 30)  # how long an address waits after too many wrong codes
TAKEOVER = seconds("TAKEOVER", 5)  # how often a second helper tries to become the first
RUN_WAIT = seconds("RUN_WAIT", 60)  # how long `run` waits for the app to connect


class AgentError(Exception):
    """Something to tell the agent or the user, in plain words."""


def log(words):
    print("procraft-agent: " + words, file=sys.stderr, flush=True)


# The pairing code


def code_file():
    return Path.home() / ".procraft-agent" / "code"


def write_code():
    """Makes a new code and saves it over the old one."""
    code = "".join(secrets.choice(ALPHABET) for _ in range(CODE_LENGTH))
    path = code_file()
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fresh = path.with_name(f"code.{os.getpid()}.{threading.get_ident()}")
    with os.fdopen(os.open(fresh, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as file:
        file.write(code + "\n")
    for left in range(20, -1, -1):
        try:
            os.replace(fresh, path)
            return code
        except PermissionError:  # Windows, while another helper is reading it
            if not left:
                fresh.unlink(missing_ok=True)
                raise
            time.sleep(0.05)


def saved_code():
    for _ in range(20):
        try:
            code = code_file().read_text("utf-8", "replace").strip().upper()
        except FileNotFoundError:
            return None
        except PermissionError:  # Windows, while it's being replaced
            time.sleep(0.05)
            continue
        return code if len(code) >= CODE_LENGTH else None
    raise AgentError(f"The pairing code in {code_file()} can't be read.")


_code_lock = threading.Lock()


def current_code():
    """The code now in the file, so a new one counts at once; made if there is none."""
    with _code_lock:
        return saved_code() or write_code()


def right_code(given):
    given = (given or "").strip().upper()
    return bool(given) and hmac.compare_digest(given.encode(), current_code().encode())


# The commands a script may use (docs/agent.md): the fields it can't do without, the others, and
# what to say of it.

LAYER = ("layer",)
BOX = ("x", "y", "w", "h")
COMMANDS = {
    "info": ((), (), "gives width, height, pixel_art, current, and layers (bottom first: id, name, "
             "visible, opacity, locked, kind)"),
    "look": ((), LAYER + ("max",), "gives a picture. layer left out: the whole artwork; max: its "
             "longest side, 1024 if left out"),
    "add_layer": ((), ("name", "as"), "gives id"),
    "select_layer": (LAYER, (), "makes it the current layer"),
    "name_layer": (("name",), LAYER, ""),
    "opacity": (("value",), LAYER, "value 0 to 1"),
    "visible": (("on",), LAYER, "on true or false"),
    "duplicate_layer": ((), LAYER + ("name", "as"), "gives id"),
    "clear": ((), LAYER, "empties the layer"),
    "rect": (BOX + ("colour",), LAYER + ("radius",), "filled; radius rounds the corners"),
    "ellipse": (BOX + ("colour",), LAYER, "filled, inside the box"),
    "line": (("points", "colour"), LAYER + ("width", "closed"), "points [[x,y],...]; closed true "
             "joins the last to the first"),
    "polygon": (("points", "colour"), LAYER, "filled; points [[x,y],...]"),
    "gradient": (BOX + ("from", "to"), LAYER + ("angle",), "from and to are colours; angle 0 is "
                 "left to right, 90 is down"),
    "pixels": (("x", "y", "rows", "palette"), LAYER, "rows: texts, one letter a pixel; palette "
               '{"r": "#ff0000"}; a . leaves the pixel as it is'),
    "replace_colour": (("from", "to"), LAYER + ("tolerance",), "tolerance 0 to 255; gives changed"),
    "outline": (("colour",), LAYER + ("width",), "round what is on the layer"),
    "shadow": (("dx", "dy", "colour"), LAYER, "behind what is on the layer"),
    "flip": ((), LAYER + ("across",), "across true: left-right, false: top-bottom"),
    "move": (("dx", "dy"), LAYER, "moves what is on the layer"),
}


def commands_text():
    lines = []
    for name, (needed, others, words) in COMMANDS.items():
        fields = ", ".join(needed + tuple(field + "?" for field in others))
        lines.append(f"- {name}" + (f": {fields}" if fields else "") + (f" ({words})" if words else ""))
    return "\n".join(lines)


def check_script(script):
    """Says what is wrong with a script before it's sent, by docs/agent.md. The values are the
    app's to check."""
    steps = script.get("steps") if isinstance(script, dict) else None
    if not isinstance(steps, list) or not steps:
        raise AgentError('A script needs "steps": a list with at least one step.')
    if not isinstance(script.get("name", ""), str):
        raise AgentError("The script's name must be a text.")
    if len(steps) > MAX_STEPS:
        raise AgentError(f"That is {len(steps)} steps; a script can have {MAX_STEPS}. Split it.")
    for number, step in enumerate(steps, 1):
        if not isinstance(step, dict) or not isinstance(step.get("do"), str):
            raise AgentError(f'step {number}: it must be an object with "do", the command\'s name.')
        name = step["do"]
        if name not in COMMANDS:
            raise AgentError(f'step {number}: there is no command "{name}". There are: '
                             + ", ".join(COMMANDS) + ".")
        needed, others, _ = COMMANDS[name]
        for field in step:
            if field != "do" and field not in needed + others:
                raise AgentError(f'step {number} ({name}): it has no field "{field}". It has: '
                                 + (", ".join(needed + others) or "none") + ".")
        missing = [field for field in needed if field not in step]
        if missing:
            raise AgentError(f"step {number} ({name}): it needs {', '.join(missing)}.")
    if len(json.dumps(script)) > MAX_SCRIPT:
        raise AgentError("The script is too big (over 1 MB). Split it.")


# The scripts waiting for the app


class Job:
    def __init__(self, script, name):
        self.id = uuid.uuid4().hex
        self.script = script
        self.name = name
        self.taken = False
        self.until = 0.0
        self.answer = None


class Hub:
    """Hands scripts to the app and its answers back."""

    def __init__(self, how_to_connect):
        self.how_to_connect = how_to_connect
        self.change = threading.Condition()
        self.waiting = collections.deque()
        self.running = {}
        self.callers = []
        self.seen = False

    def submit(self, script, name, grace, wanted):
        """Runs a script in the app and gives its answer. `wanted` turns false when whoever asked
        has gone, which withdraws a script not taken yet."""
        job = Job(script, name)
        with self.change:
            job.until = time.monotonic() + (PICKUP if self.seen else grace)
            self.waiting.append(job)
            self.change.notify_all()
            while job.answer is None:
                now = time.monotonic()
                if not job.taken:
                    if not wanted():
                        self.waiting.remove(job)
                        raise AgentError("Cancelled before ProCraft took it. Nothing was changed.")
                    if self.running:  # the app is busy with another script, not gone
                        job.until = max(job.until, now + PICKUP)
                if now >= job.until:
                    if job.taken:
                        self.running.pop(job.id, None)
                        raise AgentError(
                            f"ProCraft took the script but gave no answer in {ANSWER:g} seconds. It "
                            "may still have run: look at the artwork before trying again.")
                    self.waiting.remove(job)
                    raise AgentError(("ProCraft has stopped calling. The script was withdrawn and "
                                      "won't run later. It may be closed, asleep or in the "
                                      "background, or AI agent was turned off.\n" if self.seen
                                      else "") + self.how_to_connect())
                self.change.wait(min(job.until - now, 0.5))
            return job.answer

    def next(self, there, allowed):
        """The next script for a caller, or None. Only the newest caller gets one: an older call
        still held may be a connection the app has lost."""
        me = object()
        until = time.monotonic() + HOLD
        with self.change:
            self.seen = True
            self.callers.append(me)
            try:
                while there() and allowed():
                    if self.waiting and self.callers[-1] is me:
                        job = self.waiting.popleft()
                        job.taken = True
                        job.until = time.monotonic() + ANSWER
                        self.running[job.id] = job
                        self.change.notify_all()
                        return job
                    left = until - time.monotonic()
                    if left <= 0:
                        break
                    self.change.wait(min(left, 0.5))
                return None
            finally:
                self.callers.remove(me)
                self.change.notify_all()

    def greet(self):
        with self.change:
            self.seen = True

    def put_back(self, job):
        """The app never got it: the next caller may have it."""
        with self.change:
            if self.running.pop(job.id, None):
                job.taken = False
                job.until = time.monotonic() + PICKUP
                self.waiting.appendleft(job)
                self.change.notify_all()

    def finish(self, job_id, answer):
        """An answer for a script no longer waited for is dropped, so sending one twice is fine."""
        with self.change:
            self.seen = True
            job = self.running.pop(job_id, None)
            if job:
                job.answer = answer
                self.change.notify_all()


# The side the app calls


class Doorkeeper:
    """Slows down an address that keeps giving wrong codes."""

    def __init__(self):
        self.lock = threading.Lock()
        self.wrong = {}

    def shut(self, address):
        with self.lock:
            now = time.monotonic()
            self.wrong = {who: (count, until) for who, (count, until) in self.wrong.items()
                          if until > now}
            return self.wrong.get(address, (0, 0))[0] >= WRONG_CODES

    def note(self, address, right):
        with self.lock:
            if right:
                self.wrong.pop(address, None)
            else:
                count = self.wrong.get(address, (0, 0))[0] + 1
                self.wrong[address] = (count, time.monotonic() + LOCKOUT)


class Refused(Exception):
    def __init__(self, status, words):
        super().__init__(words)
        self.status = status


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    # On Windows "reuse" would let two helpers share the port, each getting some of the calls.
    allow_reuse_address = os.name != "nt"

    def __init__(self, address, hub):
        self.hub = hub
        self.door = Doorkeeper()
        super().__init__(address, Handler)

    def server_bind(self):
        if os.name == "nt":
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        socketserver.TCPServer.server_bind(self)  # HTTPServer's looks up a name, which can be slow
        self.server_name, self.server_port = self.server_address[:2]

    def handle_error(self, request, client_address):
        error = sys.exc_info()[1]
        if not isinstance(error, (ConnectionError, TimeoutError)):
            log(f"a call from {client_address[0]} failed: {error!r}")


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = f"{SERVER_NAME}/{VERSION}"
    sys_version = ""
    timeout = 30  # for a caller that stops halfway through sending

    def log_message(self, *_):
        pass

    def there(self):
        """Whether the caller is still on the line."""
        try:
            if select.select([self.connection], [], [], 0)[0]:
                return self.connection.recv(1, socket.MSG_PEEK) != b""
            return True
        except (OSError, ValueError):
            return False

    def allowed(self):
        return right_code(self.headers.get("X-ProCraft-Code"))

    def reply(self, status, body=None):
        data = b"" if body is None else json.dumps(body).encode()
        self.send_response(status)
        if status != 204:
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        self.unread = 0
        try:
            self.answer_post()
        except Refused as no:
            # Read what was sent, or Windows cuts the line before the caller sees the reply.
            self.connection.settimeout(2)
            try:
                self.rfile.read(min(self.unread, SMALL_BODY))
            except OSError:
                pass
            self.reply(no.status, {"error": str(no)})

    def answer_post(self):
        headers = self.headers
        length = headers.get("Content-Length", "")
        self.unread = int(length) if length.isascii() and length.isdigit() else 0
        # Web pages can't leave Origin out, nor send JSON elsewhere without asking first.
        if headers.get("Origin") is not None:
            raise Refused(403, "Web pages can't call this.")
        if headers.get_content_type() != "application/json":
            raise Refused(415, "Send JSON, with Content-Type: application/json.")
        address = self.client_address[0]
        if self.server.door.shut(address):
            raise Refused(429, f"Too many wrong codes. Wait {LOCKOUT:g} seconds.")
        given = headers.get("X-ProCraft-Code")
        right = right_code(given)
        if given or right:
            self.server.door.note(address, right)
        if not right:
            raise Refused(403, "Wrong code.")
        routes = {"/app/next": self.app_next, "/app/answer": self.app_answer,
                  "/agent/call": self.agent_call}
        route = routes.get(self.path)
        if not route:
            raise Refused(404, "There is nothing here.")
        if self.path == "/agent/call" and not ipaddress.ip_address(address).is_loopback:
            raise Refused(403, "Only from this computer.")
        if not length:
            raise Refused(411, "Say how long the body is, with Content-Length.")
        if not (length.isascii() and length.isdigit()):
            raise Refused(400, "Content-Length must be a number.")
        if self.unread > (BIG_BODY if self.path == "/app/answer" else SMALL_BODY):
            raise Refused(413, "That is too big.")
        data = self.rfile.read(self.unread)
        self.unread = 0
        try:
            body = json.loads(data)
        except (ValueError, RecursionError):
            body = None
        if not isinstance(body, dict):
            raise Refused(400, "The body must be a JSON object.")
        route(body)

    def app_next(self, body):
        if body.get("first") is True:  # the app has just connected, and says so to its user
            self.server.hub.greet()
            return self.reply(204)
        job = self.server.hub.next(self.there, self.allowed)
        if not job:
            if not self.allowed():
                raise Refused(403, "Wrong code.")
            return self.reply(204)
        try:
            self.reply(200, {"id": job.id, "name": job.name, "script": job.script})
        except OSError:
            self.server.hub.put_back(job)
            raise

    def app_answer(self, body):
        if not isinstance(body.get("id"), str) or not isinstance(body.get("answer"), dict):
            raise Refused(400, 'It needs "id" and "answer".')
        self.server.hub.finish(body["id"], body["answer"])
        self.reply(200, {})

    def agent_call(self, body):
        """A script from another copy of this helper, which found the port taken."""
        try:
            script = body.get("script")
            check_script(script)
            grace = body.get("grace")
            grace = min(max(grace, 0), 600) if isinstance(grace, (int, float)) else GRACE
            answer = self.server.hub.submit(script, script_name(script), grace, self.there)
            self.reply(200, {"answer": answer})
        except AgentError as error:
            self.reply(200, {"error": str(error)})


def script_name(script):
    return script.get("name") or "Script"


# Where the app finds this computer


def addresses():
    """This computer's addresses on its networks, each with what it is."""
    found = []
    for beyond in ("192.0.2.1", "100.100.100.100"):  # nothing is sent: it only picks a route
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as probe:
            try:
                probe.connect((beyond, 9))
                found.append(probe.getsockname()[0])
            except OSError:
                pass
    try:
        found += socket.gethostbyname_ex(socket.gethostname())[2]
    except OSError:
        pass
    named = []
    for text in dict.fromkeys(found):
        address = ipaddress.ip_address(text)
        if address.is_loopback or address.is_link_local or address.is_unspecified:
            continue
        tailscale = address in ipaddress.ip_network("100.64.0.0/10")
        named.append((text, "Tailscale" if tailscale else "home network"))
    return sorted(named, key=lambda one: one[1] == "Tailscale")


def address_lines(port, lan):
    if not lan:
        return [f"127.0.0.1:{port} (only for ProCraft on this same computer; for a phone or tablet, "
                "this helper has to be started with --lan, and any copy running without it closed)"]
    return ([f"{address}:{port} ({what})" for address, what in addresses()]
            or [f"this computer's address, port {port} (it couldn't be found; is it on a network?)"])


def how_to_connect(port, lan):
    return ("ProCraft isn't connected. Tell the user to do this, then try again:\n"
            "1. Open an artwork in ProCraft.\n"
            "2. Open Generate, tap the server's name at the top right, and scroll down to AI agent.\n"
            "3. Type this address: " + "\n   or: ".join(address_lines(port, lan)) + "\n"
            f"4. Type this code: {current_code()}\n"
            "5. Turn on Let it work here. It is off again each time the app starts.")


# Getting a script to the app, from this helper or through the one that has the port


class Link:
    def __init__(self, port, lan):
        self.port = port
        self.lan = lan
        self.lock = threading.Lock()
        self.server = None

    def own(self):
        """Takes the port if it's free. True when this helper has it."""
        with self.lock:
            if self.server:
                return True
            if self.lan and os.name != "nt":
                # Some systems let 0.0.0.0 be taken beside a helper on 127.0.0.1.
                try:
                    socket.create_connection(("127.0.0.1", self.port), 0.5).close()
                    return False
                except OSError:
                    pass
            current_code()  # there from the start, to be typed in the app
            hub = Hub(lambda: how_to_connect(self.port, self.lan))
            try:
                server = Server(("0.0.0.0" if self.lan else "127.0.0.1", self.port), hub)
            except OSError:
                return False
            threading.Thread(target=server.serve_forever, daemon=True).start()
            self.server = server
            return True

    def keep_trying(self):
        """Takes over when the helper that has the port goes."""
        while not self.own():
            time.sleep(TAKEOVER)
        log(f"listening on port {self.port}")

    def send(self, script, grace=GRACE, wanted=lambda: True):
        """Runs a script in the app and gives its answer."""
        check_script(script)
        for _ in range(3):
            if self.own():
                return self.server.hub.submit(script, script_name(script), grace, wanted)
            if self.other_helper():
                return self.forward(script, grace)
            time.sleep(0.1)  # it went just now: the port should be free
        raise AgentError(f"Port {self.port} can't be used. Try another with --port.")

    def other_helper(self):
        """Whether another copy of this helper has the port; False if nothing answers there. Asked
        without the code, so a stranger never gets it."""
        line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            line.request("POST", "/agent/call", b"{}", {"Content-Type": "application/json"})
            name = line.getresponse().getheader("Server", "")
        except ConnectionError:
            return False
        except (OSError, http.client.HTTPException):
            name = ""
        finally:
            line.close()
        if not name.startswith(SERVER_NAME + "/"):
            raise AgentError(f"Another program is using port {self.port}. Close it, or start this "
                             "helper with --port and another number, and type that in the app.")
        return True

    def forward(self, script, grace):
        line = http.client.HTTPConnection("127.0.0.1", self.port,
                                          timeout=2 * (PICKUP + ANSWER) + grace + 10)
        try:
            line.request("POST", "/agent/call", json.dumps({"script": script, "grace": grace}),
                         {"Content-Type": "application/json", "X-ProCraft-Code": current_code()})
            reply = json.loads(line.getresponse().read())
        except (OSError, ValueError, http.client.HTTPException):
            raise AgentError("The other copy of this helper stopped before it answered. The script "
                             "may have run: look at the artwork before trying again.") from None
        finally:
            line.close()
        if isinstance(reply.get("answer"), dict):
            return reply["answer"]
        raise AgentError(str(reply.get("error", "The other copy of this helper gave no answer.")))


# MCP

KNOWN_PROTOCOLS = ("2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25")
NEWEST_PROTOCOL = "2025-06-18"

INSTRUCTIONS = (
    "Works on the artwork open in the ProCraft drawing app. Start with info and look, draw with "
    "run_script, and look again to check. If a tool says ProCraft isn't connected, pass its steps "
    "on to the user.")

LAYER_SCHEMA = {"type": ["integer", "string"], "description": "A layer's id, from info."}

TOOLS = [
    {
        "name": "look",
        "description": "See the artwork open in ProCraft, or one of its layers, as a picture. Its "
        "scale is the picture's size against the artwork's: divide a place in the picture by it to "
        "get the artwork's pixels.",
        "inputSchema": {"type": "object", "properties": {
            "layer": {**LAYER_SCHEMA, "description": "A layer's id, from info. Leave it out for "
                      "the whole artwork."},
            "max": {"type": "integer", "minimum": 1, "description": "The picture's longest side in "
                    "pixels; 1024 if left out."}}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True},
    },
    {
        "name": "info",
        "description": "The artwork open in ProCraft: its size, whether it is pixel art, the "
        "current layer, and its layers, bottom first.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
        "annotations": {"readOnlyHint": True},
    },
    {
        "name": "run_script",
        "description": "Draw on the artwork open in ProCraft: a list of steps, run in order. The "
        "whole script is one step of undo for the user, and if a step fails all of it is taken "
        "back.\n\nEach step is an object with \"do\", the command, and its fields:\n"
        + commands_text() +
        "\n\nA field with ? can be left out. layer is an id from info, or a name given with \"as\" "
        "by an earlier add_layer or duplicate_layer in the same script; left out, it is the current "
        "layer. Colours are #rrggbb or #rrggbbaa. x and y are the top left corner, in pixels from "
        f"the artwork's top left. At most {MAX_STEPS} steps. Draw on a new layer unless asked to "
        "change one, and end with look to see the result.\n\nExample steps: "
        '[{"do":"add_layer","name":"Sky","as":"sky"},{"do":"rect","layer":"sky","x":0,"y":0,'
        '"w":512,"h":300,"colour":"#1a1c4c"},{"do":"look"}]',
        "inputSchema": {"type": "object", "properties": {
            "name": {"type": "string", "description": "A few words for what it does, shown to the "
                     "user in the app."},
            "steps": {"type": "array", "minItems": 1, "maxItems": MAX_STEPS, "items": {
                "type": "object", "properties": {"do": {"type": "string", "enum": list(COMMANDS)}},
                "required": ["do"]}}}, "required": ["name", "steps"], "additionalProperties": False},
    },
]


def text(words):
    return {"type": "text", "text": words}


def picture(result):
    """The PNG in a step's result, or None."""
    try:
        data = base64.b64decode(result["png"], validate=True)
    except (KeyError, TypeError, ValueError, binascii.Error):
        return None
    return data if data.startswith(b"\x89PNG\r\n\x1a\n") else None


def picture_words(result):
    return (f"{result.get('width', '?')} x {result.get('height', '?')} pixels, "
            f"scale {result.get('scale', '?')}")


def results_of(answer):
    """An answer's results apart from their pictures: [(result without png, base64 or None)]."""
    results = answer.get("results")
    apart = []
    for result in results if isinstance(results, list) else []:
        if isinstance(result, dict) and "png" in result:
            rest = {key: value for key, value in result.items() if key != "png"}
            apart.append((rest, result["png"] if picture(result) else None))
        else:
            apart.append((result, None))
    return apart


def run_tool(link, name, arguments, wanted):
    """What a tool gives: MCP content blocks. Raises AgentError for what went wrong."""
    if name == "look":
        step = {key: arguments[key] for key in ("layer", "max") if arguments.get(key) is not None}
        script = {"name": "Look", "steps": [{"do": "look", **step}]}
    elif name == "info":
        script = {"name": "Info", "steps": [{"do": "info"}]}
    else:
        steps = arguments.get("steps")
        if isinstance(steps, str):  # some agents send the list as a text
            try:
                steps = json.loads(steps)
            except ValueError:
                pass
        script = {"name": arguments.get("name") or "Script", "steps": steps}
    answer = link.send(script, wanted=wanted)
    apart = results_of(answer)
    if answer.get("ok") is not True:
        words = str(answer.get("error") or "ProCraft couldn't run it and didn't say why.")
        if name == "run_script":
            words += "\nThe whole script was taken back: nothing was changed."
        raise AgentError(words)
    if name == "info":
        return [text(json.dumps(apart[0][0] if apart else {}, ensure_ascii=False))]
    content = []
    if name == "run_script":
        content.append(text("Done. What each step gave: "
                            + json.dumps([rest for rest, _ in apart], ensure_ascii=False)))
    for number, (rest, png) in enumerate(apart, 1):
        if png:
            where = f"Step {number}, look: " if name == "run_script" else ""
            content += [{"type": "image", "data": png, "mimeType": "image/png"},
                        text(where + picture_words(rest))]
    if name == "look" and not content:
        raise AgentError("ProCraft answered without a picture.")
    return content


class Mcp:
    def __init__(self, link, source, sink):
        self.link = link
        self.source = source
        self.sink = sink
        self.lock = threading.Lock()
        self.calls = {}
        self.closed = False

    def write(self, message):
        line = json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n"
        with self.lock:
            if not self.closed:
                self.sink.write(line)
                self.sink.flush()

    def fail(self, request_id, number, words):
        self.write({"id": request_id, "error": {"code": number, "message": words}})

    def serve(self):
        for line in iter(self.source.readline, b""):
            if not line.strip():
                continue
            try:
                message = json.loads(line.decode("utf-8"))
            except (ValueError, RecursionError):
                self.fail(None, -32700, "That isn't JSON.")
                continue
            if not isinstance(message, dict):
                self.fail(None, -32600, "A message must be one JSON object.")
                continue
            self.take(message)
        for cancelled in list(self.calls.values()):
            cancelled.set()
        with self.lock:  # no half-written line as the program ends
            self.closed = True

    def take(self, message):
        method, request_id = message.get("method"), message.get("id")
        params = message.get("params")
        params = params if isinstance(params, dict) else {}
        if not isinstance(method, str):
            if "result" not in message and "error" not in message:
                self.fail(request_id, -32600, "A request needs a method.")
        elif "id" not in message:
            if method == "notifications/cancelled":
                cancelled = self.calls.get(json.dumps(params.get("requestId")))
                if cancelled:
                    cancelled.set()
        elif method == "initialize":
            asked = params.get("protocolVersion")
            self.write({"id": request_id, "result": {
                "protocolVersion": asked if asked in KNOWN_PROTOCOLS else NEWEST_PROTOCOL,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "procraft", "version": VERSION},
                "instructions": INSTRUCTIONS}})
        elif method == "ping":
            self.write({"id": request_id, "result": {}})
        elif method == "tools/list":
            self.write({"id": request_id, "result": {"tools": TOOLS}})
        elif method == "tools/call":
            name, arguments = params.get("name"), params.get("arguments") or {}
            if name not in [tool["name"] for tool in TOOLS] or not isinstance(arguments, dict):
                self.fail(request_id, -32602, f"There is no tool {name!r} that takes that.")
                return
            # On its own thread, so a ping or a cancel gets through while the app works.
            cancelled = self.calls[json.dumps(request_id)] = threading.Event()
            threading.Thread(target=self.call, args=(request_id, name, arguments, cancelled),
                             daemon=True).start()
        else:
            self.fail(request_id, -32601, f"There is no method {method}.")

    def call(self, request_id, name, arguments, cancelled):
        try:
            result = {"content": run_tool(self.link, name, arguments, lambda: not cancelled.is_set()),
                      "isError": False}
        except AgentError as error:
            result = {"content": [text(str(error))], "isError": True}
        except Exception as error:  # the agent must get an answer, whatever it is
            log(f"{name} failed: {error!r}")
            result = {"content": [text(f"The helper failed: {error}")], "isError": True}
        self.calls.pop(json.dumps(request_id), None)
        if not cancelled.is_set():
            self.write({"id": request_id, "result": result})


# The command line


def serve_stdio(link):
    source, sink = sys.stdin.buffer, sys.stdout.buffer  # bytes: UTF-8 and \n on Windows too
    sys.stdout = sys.stderr  # nothing but the protocol may go out there
    threading.Thread(target=link.keep_trying, daemon=True).start()
    Mcp(link, source, sink).serve()


def serve_terminal(link):
    if not link.own():
        raise AgentError("The helper is already running; Claude may have started it."
                         if link.other_helper() else f"Port {link.port} can't be used.")
    print("In ProCraft, open Generate, tap the server's name, scroll to AI agent and type\n  address: "
          + "\n       or: ".join(address_lines(link.port, link.lan))
          + f"\n  code:    {current_code()}\nPress Ctrl+C to stop.", flush=True)
    while True:
        time.sleep(3600)


def run_file(link, path):
    path = Path(path)
    try:
        script = json.loads(path.read_text("utf-8-sig"))
    except OSError as error:
        raise AgentError(f"{path} can't be read: {error.strerror}.") from None
    except (ValueError, RecursionError) as error:
        raise AgentError(f"{path} isn't JSON: {error}.") from None
    check_script(script)
    if link.own():
        log(f"waiting up to {RUN_WAIT:g} seconds for the app. " + how_to_connect(link.port, link.lan))
    answer = link.send(script, grace=RUN_WAIT)
    for number, (rest, png) in enumerate(results_of(answer), 1):
        if png:
            saved = path.with_name(f"{path.stem}-look-{number}.png")
            saved.write_bytes(base64.b64decode(png))
            rest["saved"] = str(saved)
            answer["results"][number - 1] = rest
    print(json.dumps(answer, indent=2, ensure_ascii=False))
    return 0 if answer.get("ok") is True else 1


def main():
    parser = argparse.ArgumentParser(
        description="Links an AI agent (Claude Code, or anything that speaks MCP) to ProCraft.")
    parser.add_argument("command", nargs="?", choices=("serve", "run", "new-code"),
                        help="left out: MCP over stdin and stdout, as Claude starts it; serve: only "
                        "the side ProCraft calls; run: send one script; new-code: a new pairing code")
    parser.add_argument("file", nargs="?", help="the script, for run")
    parser.add_argument("--lan", action="store_true",
                        help="let a phone or tablet on your networks connect, not just this computer")
    parser.add_argument("--port", type=int, default=PORT, help=f"{PORT} unless given")
    options = parser.parse_args()
    if (options.command == "run") != (options.file is not None):
        parser.error("run needs a file" if options.command == "run" else "only run takes a file")
    if not 1 <= options.port <= 65535:
        parser.error("the port is a number from 1 to 65535")
    link = Link(options.port, options.lan)
    if options.command is None:
        return serve_stdio(link)
    sys.stdout.reconfigure(encoding="utf-8")
    if options.command == "serve":
        return serve_terminal(link)
    if options.command == "run":
        return run_file(link, options.file)
    print(f"The new code is {write_code()}\nType it in ProCraft: the old one has stopped working.")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except AgentError as problem:
        log(str(problem))
        sys.exit(1)
    except KeyboardInterrupt:
        sys.exit(0)
