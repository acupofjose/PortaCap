#!/usr/bin/env bash
# Runs PortaCap for one hardware test step, records the log, and checks it.
#
#   scripts/hwtest.sh list                 list the steps
#   scripts/hwtest.sh <step>               show instructions, run the app, check the log
#   scripts/hwtest.sh check <step> [log]   check a log again (default: newest for the step)
#
# Logs and results go to target/hwtest/. Each run uses its own settings file, so a hand-picked
# mode or scaling from one step never leaks into the next. Set HWTEST_FAKE=normal to try the
# script itself without hardware. See docs/HARDWARE_TESTS.md.

set -euo pipefail

repo_root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$repo_root"
checker="tools/hwtest/check.py"
out_dir="target/hwtest"
mkdir -p "$out_dir"

newest_log() {
    ls -t "$out_dir/$1"-*.log 2>/dev/null | head -n 1
}

command_name="${1:-list}"
case "$command_name" in
    list)
        python3 "$checker" list
        exit 0
        ;;
    check)
        step="${2:?usage: hwtest.sh check <step> [log]}"
        log="${3:-$(newest_log "$step")}"
        [ -n "$log" ] || { echo "no log for step $step yet" >&2; exit 2; }
        python3 "$checker" check "$step" "$log"
        exit $?
        ;;
esac

step="$command_name"
python3 "$checker" instructions "$step" || exit 2
echo
read -r -p "Press Enter to start the app (it quits with Cmd-Q). " _

log="$out_dir/$step-$(date +%Y%m%d-%H%M%S).log"
settings="$out_dir/settings-$step.json"
rm -f "$settings"
export RUST_LOG=info PORTACAP_LOG_STATS=2 PORTACAP_SETTINGS_PATH="$repo_root/$settings"
[ -n "${HWTEST_FAKE:-}" ] && export PORTACAP_FAKE="$HWTEST_FAKE"

if [ "$step" = "tcc" ]; then
    # Test the signed bundle the way a user meets it: first launch, fresh permissions.
    cargo build --release -p portacap-app
    packaging/macos/bundle.sh target/release/portacap target/bundle
    tccutil reset Camera com.acupofjose.portacap || true
    tccutil reset Microphone com.acupofjose.portacap || true
    : > "$log"
    # `open --env NAME` without a value passes an empty value, which silences the logs, so
    # every variable is given explicitly as NAME=value.
    open -n -W --stdout "$repo_root/$log" --stderr "$repo_root/$log" \
        --env "RUST_LOG=$RUST_LOG" --env "PORTACAP_LOG_STATS=$PORTACAP_LOG_STATS" \
        --env "PORTACAP_SETTINGS_PATH=$PORTACAP_SETTINGS_PATH" \
        target/bundle/PortaCap.app
else
    cargo run --release -p portacap-app 2>&1 | tee "$log"
fi

echo
echo "Log: $log"
python3 "$checker" check "$step" "$log" | tee "$out_dir/$step.result.txt"
status=${PIPESTATUS[0]}
echo
echo "Tell Claude: \"$step is done\" (log: $log)."
exit "$status"
