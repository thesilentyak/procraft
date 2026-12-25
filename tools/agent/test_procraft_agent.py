"""Tests of procraft_agent.py, run as it really runs: `python -m unittest` in this folder.

Each has its own home folder and port, and never listens beyond this computer."""

import base64
import http.client
import json
import os
import queue
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path

import procraft_agent as agent

HERE = Path(__file__).resolve().parent
PNG = base64.b64encode(base64.b64decode(
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJg"
    "gg==")).decode()
RECT = {"do": "rect", "x": 0, "y": 0, "w": 4, "h": 4, "colour": "#ff0000"}
TIMES = {"HOLD": "1", "PICKUP": "1", "GRACE": "1.5", "ANSWER": "2", "LOCKOUT": "1",
         "TAKEOVER": "0.2", "RUN_WAIT": "10"}


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def give(script):
    """What the app would answer."""
    results = []
    for number, step in enumerate(script["steps"], 1):
        if step["do"] == "look":
            results.append({"png": PNG, "width": 1, "height": 1, "scale": 0.5})
        elif step["do"] == "info":
            results.append({"width": 64, "height": 32, "layers": [{"id": 7, "name": "Café ☕"}]})
        elif step.get("layer") == "missing":
            return {"ok": False, "error": f"step {number} ({step['do']}): no such layer",
                    "results": results}
        else:
            results.append({})
    return {"ok": True, "results": results}


class Helper:
    """The helper as Claude runs it."""

    def __init__(self, test):
        self.process = subprocess.Popen(
            [sys.executable, str(HERE / "procraft_agent.py"), "--port", str(test.port)],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=test.env)
        self.lines = queue.Queue()
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()
        self.number = 0
        test.addCleanup(self.close)

    def read(self):
        for line in self.process.stdout:
            self.lines.put(line)

    def send(self, message):
        data = message if isinstance(message, bytes) else json.dumps(
            {"jsonrpc": "2.0", **message}, ensure_ascii=False).encode()
        self.process.stdin.write(data + b"\n")
        self.process.stdin.flush()

    def receive(self):
        line = self.lines.get(timeout=15)
        assert line.endswith(b"\n") and not line.endswith(b"\r\n"), line
        return json.loads(line)

    def ask(self, method, **params):
        self.number += 1
        self.send({"id": self.number, "method": method, "params": params})
        reply = self.receive()
        assert reply["id"] == self.number, reply
        return reply

    def tool(self, name, /, **arguments):
        return self.ask("tools/call", name=name, arguments=arguments)["result"]

    def close(self):
        if self.process.poll() is None:
            self.process.stdin.close()
            try:
                self.process.wait(5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.reader.join(5)
        self.process.stdout.close()


class AgentTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.home = Path(folder.name)
        self.port = free_port()
        self.env = {**os.environ, "HOME": folder.name, "USERPROFILE": folder.name,
                    **{"PROCRAFT_AGENT_" + name: value for name, value in TIMES.items()}}
        self.scripts = []

    def code(self):
        return (self.home / ".procraft-agent" / "code").read_text().strip()

    def post(self, path, body, code=None, **headers):
        """A call as the app makes it: (status, JSON or None)."""
        line = http.client.HTTPConnection("127.0.0.1", self.port, timeout=15)
        try:
            sent = {"Content-Type": "application/json", "X-ProCraft-Code": code or self.code()}
            sent.update({name.replace("_", "-"): value for name, value in headers.items()})
            line.request("POST", path, json.dumps(body), sent)
            reply = line.getresponse()
            data = reply.read()
            return reply.status, json.loads(data) if data else None
        finally:
            line.close()

    def wait_for_port(self):
        until = time.monotonic() + 10
        while time.monotonic() < until:
            try:
                socket.create_connection(("127.0.0.1", self.port), 1).close()
                return
            except OSError:
                time.sleep(0.05)
        self.fail("the helper never listened")

    def start(self):
        helper = Helper(self)
        self.wait_for_port()
        return helper

    def app(self):
        """A fake app that polls and answers until the test ends."""
        stop = threading.Event()

        def work():
            while not stop.is_set():
                try:
                    status, job = self.post("/app/next", {"app": "ProCraft", "version": 1,
                                                          "artwork": True})
                    if status == 200:
                        self.scripts.append(job)
                        self.post("/app/answer", {"id": job["id"], "answer": give(job["script"])})
                except (OSError, http.client.HTTPException):
                    time.sleep(0.05)

        thread = threading.Thread(target=work, daemon=True)
        thread.start()
        self.addCleanup(thread.join, 10)
        self.addCleanup(stop.set)


class Protocol(AgentTest):
    def test_initialize_and_the_tools(self):
        helper = self.start()
        started = helper.ask("initialize", protocolVersion="2025-03-26", capabilities={})["result"]
        self.assertEqual(started["protocolVersion"], "2025-03-26")
        self.assertIn("tools", started["capabilities"])
        unknown = helper.ask("initialize", protocolVersion="1999-01-01")["result"]
        self.assertEqual(unknown["protocolVersion"], "2025-06-18")
        helper.send({"method": "notifications/initialized"})
        self.assertEqual(helper.ask("ping")["result"], {})
        tools = {tool["name"]: tool for tool in helper.ask("tools/list")["result"]["tools"]}
        self.assertEqual(set(tools), {"look", "info", "run_script"})
        for name in agent.COMMANDS:
            self.assertIn(f"- {name}", tools["run_script"]["description"])

    def test_what_it_does_not_know(self):
        helper = self.start()
        self.assertEqual(helper.ask("resources/list")["error"]["code"], -32601)
        self.assertEqual(helper.ask("tools/call", name="nothing")["error"]["code"], -32602)
        helper.send(b"not json")
        self.assertEqual(helper.receive()["error"]["code"], -32700)

    def test_a_ping_gets_through_while_a_script_waits(self):
        helper = self.start()
        helper.send({"id": "slow", "method": "tools/call", "params": {"name": "info"}})
        self.assertEqual(helper.ask("ping")["result"], {})
        self.assertEqual(helper.receive()["id"], "slow")


class Scripts(AgentTest):
    def test_a_script_goes_there_and_back(self):
        helper = self.start()
        self.app()
        result = helper.tool("run_script", name="Red ☕", steps=[RECT, {"do": "info"}])
        self.assertFalse(result["isError"], result)
        self.assertIn("Café ☕", result["content"][0]["text"])
        self.assertEqual(self.scripts[0]["name"], "Red ☕")
        self.assertEqual(self.scripts[0]["script"],
                         {"name": "Red ☕", "steps": [RECT, {"do": "info"}]})
        self.assertEqual(json.loads(helper.tool("info")["content"][0]["text"])["width"], 64)

    def test_a_look_gives_a_picture(self):
        helper = self.start()
        self.app()
        image = {"type": "image", "data": PNG, "mimeType": "image/png"}
        seen = helper.tool("look", layer=7, max=256)
        self.assertEqual(seen["content"][0], image)
        self.assertIn("scale 0.5", seen["content"][1]["text"])
        self.assertEqual(self.scripts[0]["script"]["steps"], [{"do": "look", "layer": 7, "max": 256}])
        drawn = helper.tool("run_script", name="Draw", steps=[RECT, {"do": "look"}])
        self.assertIn(image, drawn["content"])
        for block in drawn["content"]:
            self.assertNotIn(PNG, block.get("text", ""))

    def test_a_failed_step_is_said(self):
        helper = self.start()
        self.app()
        result = helper.tool("run_script", name="Bad", steps=[{**RECT, "layer": "missing"}])
        self.assertTrue(result["isError"])
        self.assertIn("no such layer", result["content"][0]["text"])
        result = helper.tool("run_script", name="Typo", steps=[{**RECT, "color": "#fff"}])
        self.assertIn('no field "color"', result["content"][0]["text"])
        self.assertEqual(len(self.scripts), 1)

    def test_before_the_app_connects_it_says_how(self):
        words = self.start().tool("info")
        self.assertTrue(words["isError"])
        for part in ("Generate > AI agent", f"127.0.0.1:{self.port}", self.code(), "--lan"):
            self.assertIn(part, words["content"][0]["text"])

    def test_a_script_nobody_took_is_withdrawn(self):
        helper = self.start()
        self.assertEqual(self.post("/app/next", {})[0], 204)  # the app was here, and went
        result = helper.tool("run_script", name="Late", steps=[RECT])
        self.assertTrue(result["isError"])
        self.assertIn("withdrawn", result["content"][0]["text"])
        self.assertEqual(self.post("/app/next", {})[0], 204)

    def test_a_script_with_no_answer_ends(self):
        helper = self.start()
        helper.send({"id": 1, "method": "tools/call", "params": {"name": "info"}})
        status, job = self.post("/app/next", {})
        self.assertEqual(status, 200)
        result = helper.receive()["result"]
        self.assertTrue(result["isError"])
        self.assertIn("no answer", result["content"][0]["text"])
        self.assertEqual(self.post("/app/answer", {"id": job["id"], "answer": {"ok": True}}), (200, {}))

    def test_a_caller_that_hung_up_gets_nothing(self):
        helper = self.start()
        line = http.client.HTTPConnection("127.0.0.1", self.port)
        line.request("POST", "/app/next", "{}", {"Content-Type": "application/json",
                                                 "X-ProCraft-Code": self.code()})
        time.sleep(0.2)
        line.close()
        self.app()
        self.assertFalse(helper.tool("info")["isError"])


class Door(AgentTest):
    def test_wrong_codes(self):
        self.start()
        right = self.code()
        self.assertRegex(right, "^[2-9A-HJKMNP-Z]{6}$")
        for path in ("/app/next", "/app/answer", "/agent/call", "/other"):
            self.assertEqual(self.post(path, {}, code="WRONG1")[0], 403)
        self.assertEqual(self.post("/app/next", {}, code=right.lower())[0], 204)
        for _ in range(5):
            self.assertEqual(self.post("/app/next", {}, code="WRONG1")[0], 403)
        self.assertEqual(self.post("/app/next", {}, code=right)[0], 429)
        time.sleep(1.1)
        self.assertEqual(self.post("/app/next", {}, code=right)[0], 204)

    def test_web_pages_are_refused(self):
        self.start()
        for origin in ("https://example.com", "null", ""):
            self.assertEqual(self.post("/app/next", {}, Origin=origin)[0], 403)
        self.assertEqual(self.post("/app/next", {}, Content_Type="text/plain")[0], 415)

    def test_bodies(self):
        self.start()
        self.assertEqual(self.post("/other", {})[0], 404)
        self.assertEqual(self.post("/app/next", [])[0], 400)
        self.assertEqual(self.post("/app/answer", {"id": 1})[0], 400)
        self.assertEqual(self.post("/app/next", {"big": "x" * agent.SMALL_BODY})[0], 413)
        big = {"id": "gone", "answer": {"png": "x" * agent.SMALL_BODY}}
        self.assertEqual(self.post("/app/answer", big)[0], 200)

    def test_a_new_code_counts_at_once(self):
        self.start()
        self.app()
        old = self.code()
        made = subprocess.run([sys.executable, str(HERE / "procraft_agent.py"), "new-code"],
                              env=self.env, capture_output=True, text=True, check=True)
        self.assertNotEqual(self.code(), old)
        self.assertIn(self.code(), made.stdout)
        self.assertEqual(self.post("/app/next", {}, code=old)[0], 403)


class Several(AgentTest):
    def test_a_second_helper_goes_through_the_first_then_takes_over(self):
        first = self.start()
        self.assertEqual(first.ask("ping")["result"], {})
        second = Helper(self)
        self.app()
        result = second.tool("look")
        self.assertFalse(result["isError"], result)
        self.assertEqual(result["content"][0]["type"], "image")
        self.assertTrue(second.tool("run_script", name="Bad",
                                    steps=[{**RECT, "layer": "missing"}])["isError"])
        self.assertIsNone(first.process.poll())
        first.close()
        self.assertFalse(second.tool("info")["isError"])

    def test_a_stranger_on_the_port_never_gets_the_code(self):
        heard = []
        with socket.create_server(("127.0.0.1", self.port)) as stranger:
            def answer():
                line, _ = stranger.accept()
                with line:
                    line.settimeout(5)
                    heard.append(line.recv(65536))
                    line.sendall(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            thread = threading.Thread(target=answer, daemon=True)
            thread.start()
            result = Helper(self).tool("info")
            thread.join(5)
        self.assertIn("Another program", result["content"][0]["text"])
        self.assertNotIn(b"X-ProCraft-Code", b"".join(heard))

    def test_run_sends_a_file_and_saves_the_picture(self):
        self.app()
        script = self.home / "draw.json"
        script.write_text(json.dumps({"name": "Draw", "steps": [RECT, {"do": "look"}]}))
        ran = subprocess.run([sys.executable, str(HERE / "procraft_agent.py"), "run", str(script),
                              "--port", str(self.port)], env=self.env, capture_output=True, timeout=30)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertTrue(json.loads(ran.stdout)["ok"])
        self.assertNotIn(PNG.encode(), ran.stdout)
        self.assertEqual((self.home / "draw-look-2.png").read_bytes(), base64.b64decode(PNG))


class Tables(unittest.TestCase):
    def test_the_commands_are_the_documented_ones(self):
        rows = {}
        for line in (HERE.parents[1] / "docs" / "agent.md").read_text("utf-8").splitlines():
            if line.startswith("| `"):
                name, fields = [cell.strip() for cell in line.strip("| ").split("|")][:2]
                rows[name.strip("`")] = fields
        self.assertEqual(set(rows), set(agent.COMMANDS))
        for name, (needed, others, _) in agent.COMMANDS.items():
            documented = set(rows[name].split("`")[1::2]) - {"."}  # the clear pixel
            self.assertEqual(set(needed + others), documented, name)

    def test_the_examples_read(self):
        examples = sorted((HERE / "examples").glob("*.json"))
        self.assertEqual(len(examples), 3)
        for path in examples:
            with self.subTest(path.name):
                script = json.loads(path.read_text("utf-8"))
                agent.check_script(script)
                names = set()
                for step in script["steps"]:
                    if "layer" in step:
                        self.assertIn(step["layer"], names)
                    names.add(step.get("as"))
                    for field in ("colour", "from", "to"):
                        if field in step:
                            self.assertRegex(step[field], "^#([0-9a-f]{6}|[0-9a-f]{8})$")
                    for row in step.get("rows", []):
                        self.assertEqual(len(row), 16)
                        self.assertLessEqual(set(row), set(step["palette"]) | {"."})

    def test_lan_addresses_are_named(self):
        for address, what in agent.addresses():
            self.assertFalse(address.startswith("127."))
            self.assertIn(what, ("home network", "Tailscale"))
        self.assertNotIn("--lan", "".join(agent.address_lines(8765, True)))


if __name__ == "__main__":
    unittest.main()
