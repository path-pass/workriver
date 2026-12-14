// The only program substituted in the product control. Answer the real
// Claude adapter and tell the test where it started, once per process.
const fs = require("node:fs")
const readline = require("node:readline")
if (process.env.WORKRIVER_UNRELATED || process.env.WORKRIVER_SIDECAR_FAIL) process.exit(1)
const [agent, generation] = process.env.WORKRIVER_AGENT.split("/")
fs.appendFileSync(`${__dirname}/starts`, JSON.stringify({
  agent, generation: Number(generation), cwd: process.cwd(), pid: process.pid,
  port: Number(process.env.WORKRIVER_PORT), home: process.env.WORKRIVER_HOME
}) + "\n")
const send = (frame) => console.log(JSON.stringify(frame))
readline.createInterface({ input: process.stdin }).on("line", line => {
  const f = JSON.parse(line)
  if (f.type === "control_request") {
    const response = f.request.subtype === "initialize"
      ? { claude_code_version: "2.1.340", current_permission_mode: "auto", session_state: "idle",
          models: [{ value: "default", resolvedModel: "claude-opus-5-5", supportsAutoMode: true }] }
      : {}
    send({ type: "control_response", response: { subtype: "success", request_id: f.request_id, response } })
  } else if (f.type === "user") {
    send({ type: "command_lifecycle", state: "started", command_uuid: f.uuid })
    send({ type: "result", subtype: "success", is_error: false, usage: { input_tokens: 1 } })
  }
})
