#!/bin/bash
set -euo pipefail
DEST="$HOME/Documents/Lemon Studio Source"
if [[ ! -e "$DEST" ]]; then
  [[ -n "${1:-}" && -f "$1" ]] || { echo 'Provide a local source bundle from the PC.'; exit 1; }
  git bundle list-heads "$1" >/dev/null
  git clone -- "$1" "$DEST"
elif [[ -d "$DEST/.git" ]]; then
  [[ -z "$(git -C "$DEST" status --porcelain)" ]] || { echo 'Reconcile existing changes first.'; exit 1; }
else
  echo 'Destination already exists; preserved without changes.'; exit 1
fi
git -C "$DEST" config pull.ff only
git -C "$DEST" config push.default simple
git -C "$DEST" config user.name 'Michael Lane'
git -C "$DEST" config user.email 'michael-lane@localhost'
mkdir -p "$HOME/Desktop/Lemon Studio Workflow"
cp "$DEST/packaging/workflow/WORKFLOW.md" "$HOME/Desktop/Lemon Studio Workflow/START HERE.md"
printf '#!/bin/bash\nexec bash %q\n' "$DEST/packaging/workflow/Build and Publish.command" > "$HOME/Desktop/Lemon Studio Workflow/Build and Publish.command"
printf '#!/bin/bash\nexec bash %q\n' "$DEST/packaging/workflow/Connect Publishing.command" > "$HOME/Desktop/Lemon Studio Workflow/Connect Publishing.command"
chmod +x "$HOME/Desktop/Lemon Studio Workflow/"*.command
echo 'Local Mac checkout ready. Read AGENTS.md. Run Connect Publishing once, then Build and Publish.'
