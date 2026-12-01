#!/bin/sh
# Isolated OpenWrt-style rehearsal for z2m-migrate.sh.
#
# It builds a temporary root with fake opkg/df/fuser/mosquitto/init scripts and
# real tar/sha256sum. No Routerich, serial port, MQTT broker or package manager
# is touched. The fake overlay has a byte-accurate free-space model so removal
# and rollback are checked against Installed-Size.
#
# Usage: packaging/migration/rehearse.sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
SCRIPT=$ROOT/packaging/migration/z2m-migrate.sh
WORK=$(mktemp -d /var/tmp/z2m-rehearsal.XXXXXX)
trap 'rm -rf "$WORK"' EXIT
FAKE=$WORK/bin
SYS=$WORK/root
BACKUP=$WORK/backup
mkdir -p "$FAKE" "$SYS/etc/zigbee2mqtt" "$SYS/etc/init.d" "$SYS/etc/opkg" "$SYS/dev" "$SYS/proc/4242" "$BACKUP"

: > "$SYS/dev/ttyUSB0"
printf 'node\0/opt/zigbee2mqtt/index.js\0' > "$SYS/proc/4242/cmdline"
cat > "$SYS/etc/zigbee2mqtt/configuration.yaml" <<'EOF'
mqtt:
  base_topic: zigbee2mqtt
serial:
  port: /dev/ttyUSB0
advanced:
  pan_id: 0x1a62
  channel: 11
EOF
printf 'database-entry\n' > "$SYS/etc/zigbee2mqtt/database.db"
printf '{"state":"old"}\n' > "$SYS/etc/zigbee2mqtt/state.json"
printf 'feed\n' > "$SYS/etc/opkg/customfeeds.conf"

# ---- fake package state ----------------------------------------------------
STATE=$WORK/state
FAKE_NODE_INIT=$WORK/node.init
FAKE_FUSER_PID=$WORK/fuser.pid
printf 'free=4000\nmysql=0\n' > "$STATE"
printf 'node-zigbee2mqtt 40000\nnode127 20000\nnode-bufferutil 800\nnode-serialport-bindings-cpp 1200\nnode-utf-8-validate 400\nzigbee2mqtt-rs 23904\n' > "$WORK/sizes"
for pkg in node-zigbee2mqtt node127 node-bufferutil node-serialport-bindings-cpp node-utf-8-validate; do
	printf '%s - 1.0-r1\n' "$pkg" >> "$WORK/installed"
done
# Node init exists only while node-zigbee2mqtt is installed.
cat > "$SYS/etc/init.d/zigbee2mqtt" <<'EOF'
#!/bin/sh
pidfile="$Z2M_SIM_PID/node.pid"
case "${1:-}" in
	status) [ -f "$pidfile" ] && kill -0 "$(cat "$pidfile")" 2>/dev/null ;;
	stop) [ "${FAKE_HUNG_NODE:-0}" = 1 ] && exit 0; if [ -f "$pidfile" ]; then pid=$(cat "$pidfile"); kill "$pid" 2>/dev/null || true; rm -rf "$Z2M_PROC_ROOT/$pid"; rm -f "$pidfile"; fi ;;
	start) sleep 300 & pid=$!; echo "$pid" > "$pidfile"; mkdir -p "$Z2M_PROC_ROOT/$pid"; printf 'node\0/opt/zigbee2mqtt/index.js\0' > "$Z2M_PROC_ROOT/$pid/cmdline"; printf '%s\t%s/bridge/state\t{"state":"online"}\n' "$(date +%s)" "$Z2M_BASE_TOPIC" >> "$Z2M_SIM_MQTT" ;;
	enable|disable) : ;;
esac
EOF
cat > "$SYS/etc/init.d/zigbee2mqtt-rs" <<'EOF'
#!/bin/sh
pidfile="$Z2M_SIM_PID/rust.pid"
case "${1:-}" in
	status) [ -f "$pidfile" ] && kill -0 "$(cat "$pidfile")" 2>/dev/null ;;
	stop) if [ -f "$pidfile" ]; then pid=$(cat "$pidfile"); kill "$pid" 2>/dev/null || true; rm -rf "$Z2M_PROC_ROOT/$pid"; rm -f "$pidfile"; fi ;;
	start) sleep 300 & pid=$!; echo "$pid" > "$pidfile"; mkdir -p "$Z2M_PROC_ROOT/$pid"; printf 'zigbee2mqtt-rs\0' > "$Z2M_PROC_ROOT/$pid/cmdline"; [ "${Z2M_SIM_RUST_FRESH:-1}" = 1 ] && printf '%s\t%s/bridge/state\t{"state":"online"}\n' "$(date +%s)" "$Z2M_BASE_TOPIC" >> "$Z2M_SIM_MQTT"; : ;;
	enable|disable) : ;;
esac
EOF
chmod +x "$SYS/etc/init.d/zigbee2mqtt" "$SYS/etc/init.d/zigbee2mqtt-rs"

# ---- fake commands ---------------------------------------------------------
cat > "$FAKE/opkg" <<'EOF'
#!/bin/sh
state=${FAKE_STATE:?}
installed=${FAKE_INSTALLED:?}
value() { awk -F= -v k="$1" '$1 == k {print $2}' "$state"; }
setv() { key=$1; val=$2; awk -F= -v k="$key" -v v="$val" 'BEGIN{FS=OFS="="} { if ($1 == k) { $2=v; found=1 } print } END{if(!found) print k,v}' "$state" > "$state.new"; mv "$state.new" "$state"; }
size() { awk -v p="$1" '$1 == p {print $2}' "$FAKE_SIZES"; }
case "$1" in
	list-installed) cat "$installed" ;;
	status)
		pkg=$2
		version=$(awk -v p="$pkg" '$1 == p {print $3; exit}' "$installed")
		size=$(size "$pkg")
		[ -n "$version" ] || exit 1
		printf 'Package: %s\nVersion: %s\nInstalled-Size: %s\n' "$pkg" "$version" "${size:-0}"
		;;
	list) : ;;
	remove)
		pkg=$2
		grep -q "^$pkg " "$installed" || exit 1
		awk -v p="$pkg" '$1 != p' "$installed" > "$installed.new"; mv "$installed.new" "$installed"
		free=$(value free); setv free $((free + $(size "$pkg")))
		[ "$pkg" = node-zigbee2mqtt ] && rm -f "$Z2M_INITD_DIR/zigbee2mqtt"
		[ "${FAKE_CRASH_ON_REMOVE:-}" = "$pkg" ] && [ -f "${Z2M_SIM_MIGRATE_PID:-}" ] && kill -9 "$(cat "$Z2M_SIM_MIGRATE_PID")"
		exit 0
		;;
	install)
		shift
		# accept --force-reinstall
		for arg in "$@"; do
			[ "$arg" = --force-reinstall ] && continue
			[ "$arg" = --force-space ] && continue
			base=$(basename "$arg")
			pkg=${base%%_*}
			case "$pkg" in
				zigbee2mqtt-rs)
					[ "${FAKE_FAIL_RUST:-0}" = 1 ] && { echo "simulated Rust install failure" >&2; exit 1; }
					;;
				node-zigbee2mqtt)
					cp "$FAKE_NODE_INIT" "$Z2M_INITD_DIR/zigbee2mqtt"
					chmod +x "$Z2M_INITD_DIR/zigbee2mqtt"
					;;
			esac
			if ! grep -q "^$pkg " "$installed"; then
				printf '%s - 1.0-r1\n' "$pkg" >> "$installed"
				free=$(value free); setv free $((free - $(size "$pkg")))
			fi
		done
		exit 0
		;;
	*) exit 1 ;;
esac
EOF
cat > "$FAKE/df" <<'EOF'
#!/bin/sh
# df -Pk <path>
state=${FAKE_STATE:?}
free=$(awk -F= '$1 == "free" {print $2}' "$state")
case "${2:-}" in
	*backup*) free=100000 ;;
esac
printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\n'
printf 'overlay %s %s %s /\n' "$((free + 1000))" 1000 "$free"
EOF
cat > "$FAKE/fuser" <<'EOF'
#!/bin/sh
for file in "$Z2M_SIM_PID"/*.pid; do
	[ -f "$file" ] || continue
	pid=$(cat "$file")
	kill -0 "$pid" 2>/dev/null && printf '%s\n' "$pid"
done
EOF
cat > "$FAKE/mosquitto_sub" <<'EOF'
#!/bin/sh
case "$*" in
	*bridge/info*)
		printf '{"network":{"channel":11,"extended_pan_id":"0x00124b0024c2d400","pan_id":6754}}\n'
		exit 0
		;;
esac
printf '0\t%s/bridge/state\t{"state":"online"}\n' "$Z2M_BASE_TOPIC"
exec tail -f "$Z2M_SIM_MQTT"
EOF
cat > "$FAKE/mosquitto_pub" <<'EOF'
#!/bin/sh
# -h host -t topic -m message
topic=""; message=""
while [ $# -gt 0 ]; do
	case "$1" in -t) topic=$2; shift 2 ;; -m) message=$2; shift 2 ;; *) shift ;; esac
done
printf '%s\t%s\t%s\n' "$(date +%s)" "$topic" "$message" >> "$Z2M_SIM_MQTT"
EOF
chmod +x "$FAKE"/*
cp "$SYS/etc/init.d/zigbee2mqtt" "$FAKE_NODE_INIT"
printf '4242\n' > "$FAKE_FUSER_PID"
: > "$WORK/mqtt.log"

# ---- fake ipks and backup --------------------------------------------------
make_ipk() {
	package=$1
	version=$2
	size=$3
	dir=$4
	work=$WORK/ipk-$package
	rm -rf "$work"; mkdir -p "$work/data" "$work/control"
	printf 'Package: %s\nVersion: %s\nArchitecture: aarch64_cortex-a53\nInstalled-Size: %s\n' "$package" "$version" "$((size * 1024))" > "$work/control/control"
	printf '2.0\n' > "$work/debian-binary"
	tar -C "$work/data" -czf "$work/data.tar.gz" .
	tar -C "$work/control" -czf "$work/control.tar.gz" .
	mkdir -p "$dir"
	tar -czf "$dir/${package}_${version}_aarch64_cortex-a53.ipk" -C "$work" ./debian-binary ./data.tar.gz ./control.tar.gz
}
ART=$WORK/artifacts
make_ipk zigbee2mqtt-rs 0.1.0-dev 23904 "$ART"
mkdir -p "$ART/node"
for pkg in node-zigbee2mqtt node127 node-bufferutil node-serialport-bindings-cpp node-utf-8-validate; do
	size=$(awk -v p="$pkg" '$1 == p {print $2}' "$WORK/sizes")
	make_ipk "$pkg" 1.0-r1 "$size" "$ART/node"
done
BK=$BACKUP/zigbee2mqtt-node-rehearsal
mkdir -p "$BK/node-ipk"
cp "$ART/node"/*.ipk "$BK/node-ipk/"
cp "$WORK/installed" "$BK/opkg-installed.txt"
(
	cd "$BK/node-ipk"
	sha256sum *.ipk > SHA256SUMS
)
: > "$BK/node-packages.tsv"
for pkg in node-zigbee2mqtt node127 node-bufferutil node-serialport-bindings-cpp node-utf-8-validate; do
	file=$(ls "$BK/node-ipk/${pkg}_"*.ipk | head -1)
	sha=$(sha256sum "$file" | awk '{print $1}')
	printf '%s\t%s\t%s\n' "$pkg" "1.0-r1" "$sha" >> "$BK/node-packages.tsv"
done
tar -C "$SYS" -czf "$BK/data.tar.gz" etc
printf 'rehearsal\n' > "$BK/CONFIRMED"
(cd "$BK" && find . -type f ! -name SHA256SUMS ! -name CONFIRMED -exec sha256sum {} + > SHA256SUMS)

run_apply() {
	mode=$1
	fail=$2
	fresh=$3
	free=$4
	crash=${5:-}
	hung=${6:-0}
	printf 'free=%s\n' "$free" > "$STATE"
	printf 'node-zigbee2mqtt 40000\nnode127 20000\nnode-bufferutil 800\nnode-serialport-bindings-cpp 1200\nnode-utf-8-validate 400\nzigbee2mqtt-rs 23904\n' > "$WORK/sizes"
	[ "$free" = 100 ] && printf 'node-zigbee2mqtt 1\nnode127 1\nnode-bufferutil 1\nnode-serialport-bindings-cpp 1\nnode-utf-8-validate 1\nzigbee2mqtt-rs 23904\n' > "$WORK/sizes"
	# Recreate installed set and Node init because a previous scenario removed them.
	: > "$WORK/installed"
	for pkg in node-zigbee2mqtt node127 node-bufferutil node-serialport-bindings-cpp node-utf-8-validate; do
		printf '%s - 1.0-r1\n' "$pkg" >> "$WORK/installed"
	done
	cp "$FAKE_NODE_INIT" "$SYS/etc/init.d/zigbee2mqtt"
	chmod +x "$SYS/etc/init.d/zigbee2mqtt"
	[ -f "$WORK/pid/node.pid" ] && kill "$(cat "$WORK/pid/node.pid")" 2>/dev/null || true
	[ -f "$WORK/pid/rust.pid" ] && kill "$(cat "$WORK/pid/rust.pid")" 2>/dev/null || true
	rm -f "$WORK"/pid/*.pid "$WORK/mqtt.log"
	mkdir -p "$WORK/pid"
	: > "$WORK/mqtt.log"
	sleep 300 & node_pid=$!
	printf '%s\n' "$node_pid" > "$WORK/pid/node.pid"
	mkdir -p "$SYS/proc/$node_pid"
	printf 'node\0/opt/zigbee2mqtt/index.js\0' > "$SYS/proc/$node_pid/cmdline"
	Z2M_SYSTEM_ROOT=$SYS \
	Z2M_DATA_DIR=$SYS/etc/zigbee2mqtt \
	Z2M_INITD_DIR=$SYS/etc/init.d \
	Z2M_BACKUP_ROOT=$BACKUP \
	Z2M_OVERLAY_PATH=$SYS \
	Z2M_PROC_ROOT=$SYS/proc \
	Z2M_MQTT_HOST=127.0.0.1 \
	Z2M_PORT_WAIT=2 Z2M_ONLINE_WAIT=2 \
	Z2M_RUST_IPK=$ART/zigbee2mqtt-rs_0.1.0-dev_aarch64_cortex-a53.ipk \
	Z2M_NODE_IPK_DIR=$BK/node-ipk \
	MIGRATION_APPROVED=1 \
	FAKE_STATE=$STATE FAKE_INSTALLED=$WORK/installed FAKE_SIZES=$WORK/sizes \
	Z2M_JOURNAL_SYNC=0 FAKE_FAIL_RUST=$fail FAKE_CRASH_ON_REMOVE=$crash FAKE_HUNG_NODE=$hung FAKE_NODE_INIT=$FAKE_NODE_INIT FAKE_FUSER_PID=$FAKE_FUSER_PID \
	Z2M_SIM_MQTT=$WORK/mqtt.log Z2M_SIM_PID=$WORK/pid Z2M_SIM_RUST_FRESH=$fresh \
	PATH=$FAKE:$PATH Z2M_SIM_MIGRATE_PID=$WORK/migrate.pid Z2M_SCRIPT_PATH=$SCRIPT Z2M_RUST_IPK_PATH=$ART/zigbee2mqtt-rs_0.1.0-dev_aarch64_cortex-a53.ipk sh -c 'echo $$ > "$Z2M_SIM_MIGRATE_PID"; exec sh "$Z2M_SCRIPT_PATH" apply --rust-ipk "$Z2M_RUST_IPK_PATH"'
	rc=$?
	echo "exit=$mode:$rc" >> "$WORK/result"
	return $rc
}

: > "$WORK/result"
echo "== scenario: successful apply removes Node and installs Rust"
if ! run_apply success 0 1 4000 >/tmp/rehearse-success.log 2>&1; then
	cat /tmp/rehearse-success.log; echo "expected success" >&2; exit 1
fi
grep -q 'migration OK' /tmp/rehearse-success.log || { cat /tmp/rehearse-success.log; exit 1; }
grep -q '^node-zigbee2mqtt ' "$WORK/installed" && { echo "Node package was not removed" >&2; exit 1; }
grep -q '^zigbee2mqtt-rs ' "$WORK/installed" || { echo "Rust package missing" >&2; exit 1; }
grep -q 'fresh bridge/state=online' /tmp/rehearse-success.log || { cat /tmp/rehearse-success.log; exit 1; }
grep -q 'phase=complete' "$BACKUP/migration-state" || { cat "$BACKUP/migration-state"; exit 1; }

echo "== scenario: Rust install failure triggers automatic rollback"
if run_apply fail 1 1 4000 >/tmp/rehearse-fail.log 2>&1; then
	cat /tmp/rehearse-fail.log; echo "expected apply failure" >&2; exit 1
fi
grep -q 'AUTOMATIC ROLLBACK OK' /tmp/rehearse-fail.log || { cat /tmp/rehearse-fail.log; exit 1; }
grep -q '^node-zigbee2mqtt ' "$WORK/installed" || { echo "Node not restored" >&2; exit 1; }
grep -q 'fresh bridge/state=online' /tmp/rehearse-fail.log || { cat /tmp/rehearse-fail.log; exit 1; }

echo "== scenario: stale retained state is not accepted"
if run_apply stale 0 0 4000 >/tmp/rehearse-stale.log 2>&1; then
	cat /tmp/rehearse-stale.log; echo "expected fresh-state timeout" >&2; exit 1
fi
grep -q 'no fresh bridge/state=online' /tmp/rehearse-stale.log || { cat /tmp/rehearse-stale.log; exit 1; }
grep -q 'AUTOMATIC ROLLBACK OK' /tmp/rehearse-stale.log || { cat /tmp/rehearse-stale.log; exit 1; }

echo "== scenario: insufficient projected space is refused before Node stops"
if run_apply space 0 1 100 >/tmp/rehearse-space.log 2>&1; then
	cat /tmp/rehearse-space.log; echo "expected space failure" >&2; exit 1
fi
grep -q 'insufficient projected overlay before stopping Node' /tmp/rehearse-space.log || { cat /tmp/rehearse-space.log; exit 1; }
grep -q 'AUTOMATIC ROLLBACK' /tmp/rehearse-space.log && { cat /tmp/rehearse-space.log; echo "unexpected rollback" >&2; exit 1; }
[ -f "$WORK/pid/node.pid" ] || { echo "Node was stopped on preflight space rejection" >&2; exit 1; }

echo "== scenario: incomplete Node ipk set is rejected before any service change"
backup_ipk=$(ls "$BK/node-ipk/node127_"*.ipk | head -1)
cp "$backup_ipk" "$WORK/node127.ipk"
rm -f "$backup_ipk"
(cd "$BK/node-ipk" && sha256sum *.ipk > SHA256SUMS)
(cd "$BK" && find . -type f ! -name SHA256SUMS ! -name CONFIRMED -exec sha256sum {} + > SHA256SUMS)
if run_apply missing-node 0 1 4000 >/tmp/rehearse-missing.log 2>&1; then
	cat /tmp/rehearse-missing.log; cp "$WORK/node127.ipk" "$backup_ipk"; echo "expected missing ipk failure" >&2; exit 1
fi
cp "$WORK/node127.ipk" "$backup_ipk"
(cd "$BK/node-ipk" && sha256sum *.ipk > SHA256SUMS)
(cd "$BK" && find . -type f ! -name SHA256SUMS ! -name CONFIRMED -exec sha256sum {} + > SHA256SUMS)
grep -q 'backup is missing/mismatched Node ipk' /tmp/rehearse-missing.log || { cat /tmp/rehearse-missing.log; exit 1; }
[ -f "$WORK/pid/node.pid" ] || { echo "Node was stopped before ipk verification" >&2; exit 1; }

echo "== scenario: hung Node service is bounded and killed"
if ! run_apply hung 0 1 4000 "" 1 >/tmp/rehearse-hung.log 2>&1; then
	cat /tmp/rehearse-hung.log; echo "expected hung service recovery" >&2; exit 1
fi
grep -q 'did not stop within' /tmp/rehearse-hung.log || { cat /tmp/rehearse-hung.log; exit 1; }
grep -q 'migration OK' /tmp/rehearse-hung.log || { cat /tmp/rehearse-hung.log; exit 1; }

echo "== scenario: SIGKILL after Node removal recovers after fake reboot"
if run_apply crash 0 1 4000 node-utf-8-validate >/tmp/rehearse-crash.log 2>&1; then
	cat /tmp/rehearse-crash.log; echo "expected crash" >&2; exit 1
fi
grep -q '^zigbee2mqtt-rs ' "$WORK/installed" && { echo "Rust installed before crash" >&2; exit 1; }
# Reboot: no service processes, fresh log/pid state; journal and backup remain.
[ -f "$WORK/pid/node.pid" ] && kill "$(cat "$WORK/pid/node.pid")" 2>/dev/null || true
[ -f "$WORK/pid/rust.pid" ] && kill "$(cat "$WORK/pid/rust.pid")" 2>/dev/null || true
rm -f "$WORK"/pid/*.pid
rm -rf "$SYS/proc/4242"
: > "$WORK/mqtt.log"
Z2M_SYSTEM_ROOT=$SYS \
Z2M_DATA_DIR=$SYS/etc/zigbee2mqtt \
Z2M_INITD_DIR=$SYS/etc/init.d \
Z2M_BACKUP_ROOT=$BACKUP \
Z2M_OVERLAY_PATH=$SYS \
Z2M_PROC_ROOT=$SYS/proc \
Z2M_MQTT_HOST=127.0.0.1 \
Z2M_PORT_WAIT=2 Z2M_ONLINE_WAIT=2 \
Z2M_RUST_IPK=$ART/zigbee2mqtt-rs_0.1.0-dev_aarch64_cortex-a53.ipk \
Z2M_NODE_IPK_DIR=$BK/node-ipk \
FAKE_STATE=$STATE FAKE_INSTALLED=$WORK/installed FAKE_SIZES=$WORK/sizes \
Z2M_JOURNAL_SYNC=0 FAKE_FAIL_RUST=0 FAKE_NODE_INIT=$FAKE_NODE_INIT \
Z2M_SIM_MQTT=$WORK/mqtt.log Z2M_SIM_PID=$WORK/pid Z2M_SIM_RUST_FRESH=1 \
PATH=$FAKE:$PATH sh "$SCRIPT" recover >/tmp/rehearse-recover.log 2>&1 || {
	cat /tmp/rehearse-recover.log; echo "recover failed" >&2; exit 1
}
grep -q 'RECOVERY OK' /tmp/rehearse-recover.log || { cat /tmp/rehearse-recover.log; exit 1; }
grep -q '^node-zigbee2mqtt ' "$WORK/installed" || { echo "Node not restored after recover" >&2; exit 1; }
grep -q '^zigbee2mqtt-rs ' "$WORK/installed" && { echo "Rust present after recover" >&2; exit 1; }
grep -q 'phase=rollback_complete' "$BACKUP/migration-state" || { cat "$BACKUP/migration-state"; exit 1; }

echo "rehearsal OK"
