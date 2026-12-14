#!/bin/bash
# Requires a local active desktop and uinput. Only empty snapshots are sent.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/${PROFILE:-debug}:$PWD/target/debug/examples:$PATH"
t=$(mktemp -d)
export XDG_RUNTIME_DIR=$t/run XDG_CONFIG_HOME=$t/config XDG_DATA_HOME=$t/data
mkdir -p "$XDG_CONFIG_HOME/barepad" "$t/check"
# Simulate logind becoming locked while preserving normal host checks.
export PATH="$t/check:$PATH" REAL_LOGINCTL="$(command -v loginctl)"
cat > "$t/check/loginctl" <<'CHECK'
#!/bin/sh
if [ -f "$XDG_RUNTIME_DIR/test-locked" ]; then
    echo LockedHint=yes
else
    exec "$REAL_LOGINCTL" "$@"
fi
CHECK
chmod 700 "$t/check/loginctl"
port=${PORT:-48761}
echo "bind = \"127.0.0.1\"
port = $port" > "$XDG_CONFIG_HOME/barepad/config.toml"
addr=127.0.0.1:$port
cleanup() {
    if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
    rm -rf "$t"
}
trap cleanup EXIT
start() {
    barepadd &
    pid=$!
    for _ in {1..50}; do if barepadctl status >/dev/null 2>&1; then return; fi; sleep .1; done
    exit 1
}
start
barepadctl pair --raw | client --addr "$addr" --pair --seconds 3 > "$t/client" &
child=$!
for _ in {1..50}; do
    id=$(barepadctl status | jq -r '.pending.id // empty')
    if [[ -n "$id" ]]; then break; fi
    sleep .1
done
grep -q "^Device $id$" "$t/client"
barepadctl approve "$id"
wait "$child"
grep 'Active backend' "$t/client"
kill "$pid"; wait "$pid"; unset pid
start
barepadctl config set backend mouse >/dev/null
client --addr "$addr" --seconds 8 > "$t/reconnect" &
child=$!
sleep 1.6
barepadctl status | jq -e '.connected.backend=="mouse" and .connected.rtt_ms!=null'
touch "$XDG_RUNTIME_DIR/test-locked"
sleep .7
barepadctl status | jq -e '.connected==null and .session=="locked/inactive/unknown"'
wait "$child"
rm "$XDG_RUNTIME_DIR/test-locked"
client --addr "$addr" --seconds 8 > "$t/unlocked" &
child=$!
sleep .8
barepadctl status | jq -e '.connected.backend=="mouse"'
barepadctl forget "$id"
wait "$child"
barepadctl status | jq -e '.connected==null and .trusted=={}'
if client --addr "$addr" --seconds 1 > "$t/revoked" 2>&1; then exit 1; fi
grep -F 'server response 10 [1]' "$t/revoked"
echo "Smoke test passed"
