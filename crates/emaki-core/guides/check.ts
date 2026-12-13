// The agent's last step, whatever model it runs on: each time it is about
// to finish, checks/check.sh runs in the folder it is working in. If the
// script exits with anything but 0, what it printed goes back to the agent
// and it keeps working, three times at most for one request.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { ExtensionAPI } from "@earendil-works/pi-coding-agent";

const SCRIPT = join(dirname(fileURLToPath(import.meta.url)), "..", "checks", "check.sh");
const MOST = 3;

export default function (pi: ExtensionAPI) {
  let tries = 0;
  // A new request from the person starts the count again.
  pi.on("before_agent_start", async (event) => {
    if (event.messageType === "user") tries = 0;
  });
  pi.on("agent_before_settle", async (event) => {
    if (tries >= MOST) return;
    const result = await pi.exec("sh", [SCRIPT], { timeout: 120_000 });
    if (result.code === 0) return;
    tries += 1;
    const said = `${result.stdout}${result.stderr}`.trim().slice(-4000);
    return {
      entries: [
        ...event.entries,
        { type: "custom_message", customType: "check", content: `The check failed (${tries} of ${MOST}). Fix this, then finish:\n\n${said}`, display: true },
      ],
      continue: true,
    };
  });
}
