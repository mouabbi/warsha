"""Records a short session with a real hc, as test data for warsha-session.

Usage: python record-hc.py <path of hc> <file for the bytes that hc sends>

It runs on a GitHub runner (.github/workflows/hc.yml), with its own hc session.
"""

import json
import os
import struct
import subprocess
import sys
import threading

DATA, CREDIT, CLOSE, RESIZE = 0, 1, 2, 3
PROGRAM = (
    "import sys\n"
    "print('ready \\u00e9\\u4e16\\U0001f600', flush=True)\n"
    "name = input()\n"
    "for n in range(400): print(n, '\\x1b[3%dm' % (n % 8) + 'colour' * 8 + '\\x1b[0m')\n"
    "print('bye', name, flush=True)\n"
    "sys.exit(3)\n"
)


class Client:
    def __init__(self, hc, env):
        self.process = subprocess.Popen(
            [hc, "connect"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env
        )
        self.received = b""
        self.position = 0
        self.last_id = 0
        self.streams = {}
        self.closed = {}

    def read(self, length):
        """The next bytes, exactly as many as asked."""
        while len(self.received) < self.position + length:
            chunk = self.process.stdout.read1(65536)
            if not chunk:
                raise EOFError(f"hc ended the connection, exit code {self.process.wait()}")
            self.received += chunk
        self.position += length
        return self.received[self.position - length : self.position]

    def send(self, channel, kind, payload):
        frame = struct.pack("<IBI", channel, kind, len(payload)) + payload
        self.process.stdin.write(frame)
        self.process.stdin.flush()

    def hello(self):
        request = {"jsonrpc": "2.0", "id": 0, "method": "hello", "params": {"framed": True}}
        self.process.stdin.write(json.dumps(request).encode() + b"\n")
        self.process.stdin.flush()
        line = b""
        while not line.endswith(b"\n"):
            line += self.read(1)
        return json.loads(line)["result"]

    def step(self):
        """Takes one frame. Returns a JSON-RPC message, or None for a stream frame."""
        channel, kind, length = struct.unpack("<IBI", self.read(9))
        payload = self.read(length)
        if channel == 0 and kind == DATA:
            return json.loads(payload)
        if kind == DATA:
            self.streams[channel] = self.streams.get(channel, b"") + payload
            self.send(channel, CREDIT, struct.pack("<I", length))
        elif kind == CLOSE:
            self.closed[channel] = json.loads(payload or b"null")
        return None

    def call(self, method, **params):
        self.last_id += 1
        request = {"jsonrpc": "2.0", "id": self.last_id, "method": method, "params": params}
        self.send(0, DATA, json.dumps(request).encode())
        while True:
            message = self.step()
            if message and message.get("id") == self.last_id:
                return message

    def until(self, channel, text):
        while text not in self.streams.get(channel, b""):
            self.step()


def main(hc, target):
    env = dict(os.environ, HC_SESSION="warsha-test")
    subprocess.run([hc, "server", "start"], env=env, check=True, timeout=60)
    client = Client(hc, env)
    # A program that waits for ever would otherwise block the runner.
    timer = threading.Timer(90, client.process.kill)
    timer.start()
    try:
        hello = client.hello()
        print(json.dumps(hello, indent=1))
        events = client.call("events.subscribe")["result"]["channel"]
        size = {"cols": 100, "rows": 30}
        argv = [sys.executable, "-X", "utf8", "-c", PROGRAM]
        started = client.call("terminal.run", argv=argv, size=size, labels={"app": "warsha"})
        address = started["result"]["address"]
        attached = client.call("terminal.attach", terminal=address, history=100, **size)["result"]
        channel = attached["channel"]
        client.until(channel, b"ready")
        client.send(channel, RESIZE, struct.pack("<HH", 90, 25))
        client.until(events, b'"type":"size"')
        client.send(channel, DATA, b"Warsha\r")
        while channel not in client.closed:
            client.step()
        print("closed:", client.closed[channel])
        client.until(events, b'"type":"finished"')
        print(client.call("terminal.attach", terminal="t999", **size))
        print(client.call("terminal.list", all=True)["result"]["terminals"][0]["state"])
    finally:
        timer.cancel()
        client.process.kill()
        subprocess.run([hc, "server", "stop"], env=env, timeout=60)
    with open(target, "wb") as file:
        file.write(client.received[: client.position])
    print(client.position, "bytes recorded")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
