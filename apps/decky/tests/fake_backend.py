#!/usr/bin/env python3
"""A stand-in for ``fgsa-backend`` that speaks the same line protocol (JSON-RPC 2.0, one JSON
object per line on stdin / stdout; events are ``event`` notifications; logs go to stderr).

Methods (for the tests of main.py):
  echo     answers with its params
  env      answers with the environment, the working directory and the uid of this process
  sleep    {"seconds": s, "value": v}: answers v after s seconds (on its own thread: calls overlap)
  fail     answers with a JSON-RPC error whose ``data`` is an RpcError
  proto    answers with a JSON-RPC protocol error (data is a text)
  emit     {"events": [..]}: sends the events as notifications, then answers
  crash    exits at once, without answering
  hang     ignores the end of stdin (to test that shutdown terminates it)
Every start appends its pid to ``$HOME/starts.log``.
"""

import json
import os
import signal
import sys
import threading
import time

lock = threading.Lock()


def send(obj):
    with lock:
        sys.stdout.write(json.dumps(obj) + "\n")
        sys.stdout.flush()


def answer(request_id, result=None, error=None):
    if error is not None:
        send({"jsonrpc": "2.0", "id": request_id, "error": error})
    else:
        send({"jsonrpc": "2.0", "id": request_id, "result": result})


def handle(request):
    request_id = request.get("id")
    method = request.get("method")
    params = request.get("params")
    if method == "echo":
        answer(request_id, params)
    elif method == "env":
        answer(request_id, {"env": dict(os.environ), "cwd": os.getcwd(), "uid": os.getuid()})
    elif method == "sleep":
        time.sleep(float(params.get("seconds", 0)))
        answer(request_id, params.get("value"))
    elif method == "fail":
        data = {"code": "not_found", "params": {"kind": "game", "id": "steam:1"}, "message_key": "error.not_found", "detail": "fake"}
        answer(request_id, error={"code": -32000, "message": "not_found", "data": data})
    elif method == "proto":
        answer(request_id, error={"code": -32600, "message": "invalid_request", "data": "jsonrpc must be \"2.0\""})
    elif method == "emit":
        for event in params.get("events", []):
            send({"jsonrpc": "2.0", "method": "event", "params": event})
        answer(request_id, "emitted")
    elif method == "crash":
        os._exit(3)
    elif method == "hang":
        answer(request_id, "hanging")
        globals()["hang"] = True
    else:
        answer(request_id, error={"code": -32601, "message": "method_not_found", "data": {"code": "method_not_found", "params": {"method": method}, "message_key": "error.method_not_found"}})


def main():
    if "--version" in sys.argv:
        print("fgsa-backend 9.9.9")
        return 0
    home = os.environ.get("HOME")
    if home:
        try:
            with open(os.path.join(home, "starts.log"), "a") as log:
                log.write("%d\n" % os.getpid())
        except OSError:
            pass
    sys.stderr.write("[WARN] fake: started\n")
    sys.stderr.flush()
    threads = []
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        thread = threading.Thread(target=handle, args=(json.loads(line),))
        thread.start()
        threads.append(thread)
    if globals().get("hang"):
        signal.signal(signal.SIGTERM, signal.SIG_DFL)
        while True:
            time.sleep(60)
    for thread in threads:
        thread.join()
    return 0


if __name__ == "__main__":
    sys.exit(main())
