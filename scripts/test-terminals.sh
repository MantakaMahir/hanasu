#!/usr/bin/env bash
# Pastes into real terminal windows and checks that the text arrives on one line and nothing
# runs before Enter. Needs X11 with a window manager; CI runs it under xvfb-run.
set -euo pipefail
work=$(mktemp -d)
export HANASU_TYPED="$work/typed.txt"
printf 'read -r line\nprintf "%%s\\n" "$line" > "%s"\nsleep 1\n' "$HANASU_TYPED" > "$work/read.sh"
openbox & sleep 2
status=0
for terminal in "xfce4-terminal --disable-server -x" "konsole -e" "gnome-terminal --wait --"; do
    rm -f "$HANASU_TYPED"
    $terminal bash "$work/read.sh" & opened=$!
    if cargo test --locked --jobs 2 pastes_one_line_into_a_real_terminal -- --ignored --nocapture; then
        echo "ok: $terminal"
    else
        echo "FAILED: $terminal"; status=1
    fi
    kill "$opened" 2>/dev/null || true
    sleep 2
done
exit "$status"
