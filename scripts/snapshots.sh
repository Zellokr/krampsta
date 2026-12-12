#!/usr/bin/env bash
# Renders Krampsta's reference stills headlessly into assets/screenshots/ (no window, real renderer).
# Usage: scripts/snapshots.sh [--check]    (Git Bash on Windows works)
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p krampsta-app
# Honour CARGO_TARGET_DIR, so stills can be rendered while target/debug/krampsta.exe is running
# (Windows locks a running executable).
BIN="${CARGO_TARGET_DIR:-target}/debug/krampsta"
[ -x "$BIN.exe" ] && BIN="$BIN.exe"
OUT=assets/screenshots
# The simulated agent, whatever keys this machine has: stills must not depend on the environment
# (nor wait on a network model list).
export KRAMPSTA_PROVIDER=mock
mkdir -p "$OUT"
snap() { "$BIN" --snap "$OUT/$1.png" --size "${2:-1200x800}" --scale 1 "${@:3}" > /dev/null; echo "  $OUT/$1.png"; }
snap krampsta
for scene in empty changes-empty changes change-failed command checks approval approval-long approval-apply approval-mcp approval-secret approval-applying approval-copy approval-checks running tools thinking reasoning summary not-summarized git-errors plan tool-writing question question-answered interleaved user-command pasted attached-file leader queued stop-armed rewind folded yolo completed failed cancelled settings api-key api-key-saved signed-in sign-in sign-in-failed session-menu rename search palette code-copied message-menu message-menu-user delete-session light provider-picker effort-picker limits model-picker model-error projects workspace-look remove-worktree edit image fresh cost prices mcp-servers files docs docs-open mention touched review-comments context context-menu agents agents-jump agents-empty agents-map timeline repo-map repo-map-activity map-replay module-graph module-graph-no-path slash loaded-skills agent-skills sessions plan-pill steer git git-branches-failed shot-compare shot-compare-differences worktree commit history history-commit history-push browser browser-empty terminal no-project opening-project rail skills skill-url skill-review machines machine-add machine-new-session remote-session remote-provider-picker; do snap "$scene" 1200x800 --scene "$scene"; done
# Narrow windows: give the side panes a moment to fold away (they close after the first layout).
snap narrow 800x560 --scene completed --at 1.0
# The interface at 130 %: the window is narrower in its points, so the panel folds away.
snap zoomed 1200x800 --scene zoomed --at 1.0
snap split 1200x800 --scene split --at 1.0
# The image decodes on Rune's workers: give it a moment.
snap reply-image 1200x800 --scene reply-image --at 1.0
# Diagrams lay out for the measured column width, known after the first layout.
snap mermaid 1200x800 --scene mermaid --at 1.0
# The diagram viewer: a wide diagram opened larger, fitted to the window.
snap diagram 1200x800 --scene diagram --at 1.0
# The conversation as wide as the pane: a wide window, so it shows past the reading column.
snap wide 1600x800 --scene wide
# The MCP section sits low in Settings: a taller window shows the form whole.
snap mcp-add 1200x1200 --scene mcp-add
# Usage sits low in Settings too.
snap usage 1200x1400 --scene usage
# Read far up a long conversation: the button back to the latest messages.
snap jump-latest 1200x800 --scene long --script scripts/jump-latest.json --at mark:end
snap send-message 1200x800 --script scripts/send-message.json --at mark:end
"$BIN" --tree "$OUT/krampsta-tree.json" --size 1200x800 > /dev/null && echo "  $OUT/krampsta-tree.json"
# Stills are deterministic, so the committed ones are the reference: only those listed here
# changed (M) or are new (??), and only they need a look. `--check` fails when any did.
changed=$(git status --porcelain -- "$OUT"/*.png)
if [ -z "$changed" ]; then
  echo "No still changed."
else
  echo "Changed stills (look at these, then commit the good ones):"
  echo "$changed"
  [ "${1:-}" = "--check" ] && exit 1
fi
