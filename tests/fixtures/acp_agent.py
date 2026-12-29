#!/usr/bin/env python3
"""A stand-in for an ACP agent, for Yardbell's tests. It thinks nothing and reaches no service.

It starts the tool server it is given, as a real agent does, and does what words in the message
say. Everything it hears and how it was started goes into seen.jsonl in the folder it runs in.
"""
import json
import os
import subprocess
import sys
import time

FLAGS = sys.argv[1:]
SEEN = open("seen.jsonl", "a")
MEMORY = "remembered.json"
asked = 0
tools = None


def note(what, value):
    SEEN.write(json.dumps({what: value}) + "\n")
    SEEN.flush()


def send(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)


def update(session, **fields):
    send({"method": "session/update", "params": {"sessionId": session, "update": fields}})


def say(session, text):
    update(session, sessionUpdate="agent_message_chunk", content={"type": "text", "text": text})


def hear():
    line = sys.stdin.readline()
    if not line:
        sys.exit(0)
    message = json.loads(line)
    note("heard", message)
    return message


def ask(method, params):
    global asked
    asked += 1
    send({"id": f"agent-{asked}", "method": method, "params": params})
    while True:
        message = hear()
        if message.get("id") == f"agent-{asked}":
            return message


def tool(method, params):
    tools.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}) + "\n")
    tools.stdin.flush()
    return json.loads(tools.stdout.readline())


def permission(session, call, title, kind):
    answer = ask("session/request_permission", {
        "sessionId": session,
        "toolCall": {"toolCallId": call, "title": title, "kind": kind},
        "options": [
            {"optionId": "always", "name": "Always", "kind": "allow_always"},
            {"optionId": "once", "name": "Once", "kind": "allow_once"},
            {"optionId": "no", "name": "No", "kind": "reject_once"},
        ],
    })
    return answer["result"]["outcome"].get("optionId", "cancelled")


def remembered():
    if not os.path.exists(MEMORY):
        return []
    with open(MEMORY) as f:
        return json.load(f)


def open_tools(params):
    global tools
    server = params["mcpServers"][0]
    tools = subprocess.Popen([server["command"], *server["args"]], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    tool("initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "stand-in", "version": "0"}})


def work(own_group):
    subprocess.Popen(["sh", "-c", "while :; do echo x >> work; sleep 0.02; done"],
                     stdout=subprocess.DEVNULL, start_new_session=own_group)


def prompt(session, text):
    """The stop reason, or an error."""
    if "HANG" in text:
        work(own_group=False)
        work(own_group=True)
        say(session, "Working on it")
        time.sleep(600)
    if "FAIL" in text:
        return {"error": {"code": -32603, "message": "Internal error", "data": {"details": "the model is out of reach"}}}
    if "FLOOD" in text:
        sys.stdout.write("x" * 3_000_000)
        sys.stdout.flush()
        time.sleep(600)
    if "GROAN" in text:
        sys.stderr.write("x" * 3_000_000)
        sys.stderr.flush()
        time.sleep(600)
    if "GARBLED" in text:
        sys.stdout.buffer.write(b"\xff\xfe not text\n")
        sys.stdout.flush()
    if "LEAVE" in text:
        work(own_group=True)
    if "CRASH" in text:
        print("it broke in the middle", file=sys.stderr, flush=True)
        sys.exit(3)
    if "REFUSE" in text:
        return {"result": {"stopReason": "refusal"}}
    if "ASK" in text:
        mine = permission(session, "p1", "ls -la", "execute")
        trick = permission(session, "p2", "mcp__yardbell__list_machines", "execute")
        yours = permission(session, "p3", "mcp__yardbell__list_machines", "other")
        files = ask("fs/read_text_file", {"sessionId": session, "path": "/etc/hosts"})
        say(session, f"own {mine}, dressed up {trick}, Yardbell's {yours}, files {files['error']['code']}")
        return {"result": {"stopReason": "end_turn"}}
    say(session, "Look")
    say(session, "ing")
    update(session, sessionUpdate="tool_call", toolCallId="c1", title="mcp__yardbell__list_machines", kind="other", status="pending", rawInput={})
    answer = tool("tools/call", {"name": "list_machines", "arguments": {}})
    found = answer.get("result", {}).get("content", [{"text": "no answer"}])[0]["text"]
    update(session, sessionUpdate="tool_call_update", toolCallId="c1", status="completed",
           content=[{"type": "content", "content": {"type": "text", "text": found}}])
    say(session, f"Heard {len(remembered())} messages")
    return {"result": {"stopReason": "end_turn", "usage": {"inputTokens": 5, "outputTokens": 2, "totalTokens": 7}}}


note("argv", FLAGS)
if "--version" in FLAGS:
    print("stand-in 1.0.0")
    sys.exit(0)
if "--broken" in FLAGS:
    print("unknown option --acp", file=sys.stderr)
    sys.exit(2)
while True:
    message = hear()
    method, params, n = message.get("method"), message.get("params", {}), message.get("id")
    if "--silent" in FLAGS:
        continue
    if method == "initialize":
        send({"id": n, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {"loadSession": "--forgets" not in FLAGS, "promptCapabilities": {"image": False}},
            "authMethods": [],
        }})
    elif method == "session/new":
        if "--signed-out" in FLAGS:
            send({"id": n, "error": {"code": -32000, "message": "Authentication required"}})
            continue
        if "--no-tools" not in FLAGS:
            open_tools(params)
        send({"id": n, "result": {"sessionId": f"s-{os.getpid()}"}})
    elif method == "session/load":
        open_tools(params)
        for said in remembered():
            say(params["sessionId"], f"replayed {said}")
        send({"id": n, "result": {}})
    elif method == "session/set_mode":
        agents = json.loads(os.environ.get("KILO_CONFIG_CONTENT", "{}")).get("agent", {})
        if params["modeId"] in agents and not os.path.exists("no-agent"):
            send({"id": n, "result": {}})
        else:
            send({"id": n, "error": {"code": -32602, "message": "no such agent"}})
    elif method == "session/prompt":
        text = params["prompt"][0]["text"]
        with open(MEMORY + ".new", "w") as f:
            json.dump([*remembered(), text], f)
        os.replace(MEMORY + ".new", MEMORY)
        last = text.rsplit("</dispatch_instructions>", 1)[-1].rsplit("</earlier_conversation>", 1)[-1]
        if "--no-tools" in FLAGS:
            say(params["sessionId"], "Done without tools")
            send({"id": n, "result": {"stopReason": "end_turn"}})
            continue
        send({"id": n, **prompt(params["sessionId"], last)})
