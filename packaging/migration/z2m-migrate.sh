#!/bin/sh
# Router-side production migration helper for zigbee2mqtt-rs.
#
# Safety rules encoded here:
# - backup root must be writable, persistent and outside /tmp;
# - a backup is CONFIRMED only after SHA256SUMS verifies;
# - Node packages are removed only after the confirmed backup, and only the
#   recorded node package set;
# - free overlay space is measured after removal and before Rust install;
# - a failed apply attempts a real rollback; if that fails the script says so
#   and never claims success;
# - direct direct bridge/state checks use a fresh live message, not a retained
#   Node message;
# - no StartCommissioning / NV restore / network-key write is performed.
#
# Usage:
#   z2m-migrate.sh preflight
#   z2m-migrate.sh backup
#   z2m-migrate.sh apply --rust-ipk /path/zigbee2mqtt-rs.ipk
#   z2m-migrate.sh rollback [--restore-data]
#   z2m-migrate.sh status
set -eu

SYSROOT=${Z2M_SYSTEM_ROOT:-}
sys_path() {
	case "$1" in
		/*) printf '%s%s' "$SYSROOT" "$1" ;;
		*) printf '%s/%s' "$SYSROOT" "$1" ;;
	esac
}

DATA_DIR=${Z2M_DATA_DIR:-$(sys_path /etc/zigbee2mqtt)}
INITD_DIR=${Z2M_INITD_DIR:-$(sys_path /etc/init.d)}
BACKUP_ROOT=${Z2M_BACKUP_ROOT:-}
RUST_IPK=${Z2M_RUST_IPK:-}
NODE_IPK_DIR=${Z2M_NODE_IPK_DIR:-}
NODE_SERVICE=${Z2M_NODE_SERVICE:-zigbee2mqtt}
RUST_SERVICE=${Z2M_RUST_SERVICE:-zigbee2mqtt-rs}
PORT_WAIT=${Z2M_PORT_WAIT:-30}
ONLINE_WAIT=${Z2M_ONLINE_WAIT:-60}
BASE_TOPIC=${Z2M_BASE_TOPIC:-zigbee2mqtt}
MQTT_HOST=${Z2M_MQTT_HOST:-127.0.0.1}
OVERLAY_PATH=${Z2M_OVERLAY_PATH:-$(sys_path /)}
OPKG=${Z2M_OPKG:-opkg}
DF=${Z2M_DF:-df}
FUSER=${Z2M_FUSER:-fuser}
MOSQUITTO_SUB=${Z2M_MOSQUITTO_SUB:-mosquitto_sub}
MOSQUITTO_PUB=${Z2M_MOSQUITTO_PUB:-mosquitto_pub}
PROC_ROOT=${Z2M_PROC_ROOT:-/proc}
RESERVE_KB=${Z2M_RESERVE_KB:-2048}
NODE_PACKAGES=${Z2M_NODE_PACKAGES:-"node-zigbee2mqtt node127 node-bufferutil node-serialport-bindings-cpp node-utf-8-validate"}

say() { printf '%s\n' "$*" >&2; }
die() { say "ERROR: $*"; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "missing command: $1"; }
approved() { [ "${MIGRATION_APPROVED:-}" = "1" ] || die "set MIGRATION_APPROVED=1 after explicit approval"; }

require_backup_root() {
	[ -n "$BACKUP_ROOT" ] || die "Z2M_BACKUP_ROOT is required"
	case "$BACKUP_ROOT" in /tmp/*|/tmp) die "backup root must not be /tmp" ;; esac
	[ -d "$BACKUP_ROOT" ] || die "backup root does not exist: $BACKUP_ROOT"
	[ -w "$BACKUP_ROOT" ] || die "backup root is not writable: $BACKUP_ROOT"
}

serial_port() {
	[ -r "$DATA_DIR/configuration.yaml" ] || return 0
	awk '/^[[:space:]]*port:[[:space:]]*\// {print $2; exit}' "$DATA_DIR/configuration.yaml"
}

port_path() {
	port=$(serial_port)
	[ -n "${port:-}" ] || return 0
	sys_path "$port"
}

port_owner() {
	port=$(port_path)
	[ -n "${port:-}" ] || return 0
	if [ -n "${FUSER:-}" ] && command -v "$FUSER" >/dev/null 2>&1; then
		"$FUSER" "$port" 2>/dev/null | tr -s ' ' || true
	elif command -v lsof >/dev/null 2>&1; then
		lsof "$port" 2>/dev/null | awk 'NR>1 {print $2}' | sort -u || true
	fi
}

process_name() {
	[ -n "${1:-}" ] || return 0
	tr '\0' ' ' < "$PROC_ROOT/$1/cmdline" 2>/dev/null || true
}

service_running() {
	[ -x "$INITD_DIR/$1" ] && "$INITD_DIR/$1" status >/dev/null 2>&1
}

df_free_kb() {
	"$DF" -Pk "$1" | awk 'NR==2 {print $4}'
}

wait_port_release() {
	port=$(port_path)
	[ -n "${port:-}" ] || return 0
	i=0
	while [ "$i" -lt "$PORT_WAIT" ]; do
		[ -z "$(port_owner)" ] && return 0
		sleep 1
		i=$((i + 1))
	done
	die "serial port $port is still owned by: $(port_owner)"
}

wait_port_owner_matching() {
	pattern=$1
	port=$(port_path)
	[ -n "${port:-}" ] || return 0
	i=0
	while [ "$i" -lt "$PORT_WAIT" ]; do
		owners=$(port_owner)
		if [ -n "$owners" ]; then
			for pid in $owners; do
				process_name "$pid" | grep -q "$pattern" && return 0
			done
		fi
		sleep 1
		i=$((i + 1))
	done
	die "serial port $port is not held by $pattern"
}

# Subscribe before the service starts. A ping topic proves the subscription is
# connected; all lines received up to that point (including a retained Node
# bridge/state) are ignored by the baseline line count.
WATCH_FILE=""
WATCH_PID=""
WATCH_BASELINE=0

start_bridge_watch() {
	command -v "$MOSQUITTO_SUB" >/dev/null 2>&1 || die "mosquitto_sub is required for fresh bridge/state verification"
	command -v "$MOSQUITTO_PUB" >/dev/null 2>&1 || die "mosquitto_pub is required for fresh bridge/state verification"
	WATCH_FILE=$(mktemp) || die "cannot create bridge state watch file"
	PING_TOPIC="$BASE_TOPIC/migration-ping-$$-$(date +%s)"
	"$MOSQUITTO_SUB" -h "$MQTT_HOST" -t "$BASE_TOPIC/bridge/state" -t "$PING_TOPIC" \
		-F '%U	%t	%p' > "$WATCH_FILE" 2>/dev/null &
	WATCH_PID=$!
	i=0
	while [ "$i" -lt 20 ]; do
		"$MOSQUITTO_PUB" -h "$MQTT_HOST" -t "$PING_TOPIC" -m "ready-$i" >/dev/null 2>&1 || true
		sleep 1
		if grep -q "$PING_TOPIC" "$WATCH_FILE" 2>/dev/null; then
			# A short settle lets the retained bridge/state arrive too.
			sleep 1
			WATCH_BASELINE=$(wc -l < "$WATCH_FILE" | tr -d ' ')
			say "bridge watch connected; ignoring $WATCH_BASELINE pre-start line(s)"
			return 0
		fi
		i=$((i + 1))
	done
	stop_bridge_watch
	die "could not establish a fresh MQTT bridge/state subscription"
}

stop_bridge_watch() {
	if [ -n "${WATCH_PID:-}" ]; then
		kill "$WATCH_PID" 2>/dev/null || true
		wait "$WATCH_PID" 2>/dev/null || true
		WATCH_PID=""
	fi
	if [ -n "${WATCH_FILE:-}" ]; then
		rm -f "$WATCH_FILE"
		WATCH_FILE=""
	fi
}

wait_bridge_online() {
	[ -n "${WATCH_FILE:-}" ] || die "bridge watch was not started"
	i=0
	while [ "$i" -lt "$ONLINE_WAIT" ]; do
		if awk -v skip="$WATCH_BASELINE" 'NR > skip && /online/ { found=1 } END { exit !found }' "$WATCH_FILE"; then
			stop_bridge_watch
			return 0
		fi
		sleep 1
		i=$((i + 1))
	done
	stop_bridge_watch
	die "no fresh bridge/state=online within ${ONLINE_WAIT}s"
}

network_identity() {
	# Hashes only: never prints the network key or full configuration.
	out=$1
	{
		printf 'config_sha256 %s\n' "$(sha256sum "$DATA_DIR/configuration.yaml" | awk '{print $1}')"
		[ -f "$DATA_DIR/database.db" ] && printf 'database_sha256 %s\n' "$(sha256sum "$DATA_DIR/database.db" | awk '{print $1}')"
		[ -f "$DATA_DIR/state.json" ] && printf 'state_sha256 %s\n' "$(sha256sum "$DATA_DIR/state.json" | awk '{print $1}')"
		awk '/^[[:space:]]*(pan_id|channel|ext_pan_id):/ {print $1, $2}' "$DATA_DIR/configuration.yaml" 2>/dev/null || true
	} > "$out"
}

ipk_installed_kb() {
	ipk=$1
	work=$(mktemp -d) || return 1
	if ! tar -xzf "$ipk" -C "$work" ./control.tar.gz 2>/dev/null; then
		rm -rf "$work"
		return 1
	fi
	if ! tar -xzf "$work/control.tar.gz" -C "$work" 2>/dev/null; then
		rm -rf "$work"
		return 1
	fi
	value=$(awk '/^Installed-Size:/ {print $2; exit}' "$work/control" 2>/dev/null || true)
	rm -rf "$work"
	[ -n "$value" ] || return 1
	printf '%s\n' "$value"
}

node_packages_from_backup() {
	dest=$1
	for package in $NODE_PACKAGES; do
		if grep -q "^$package " "$dest/opkg-installed.txt" 2>/dev/null; then
			printf '%s\n' "$package"
		fi
	done
}

node_ipk_for() {
	package=$1
	dest=$2
	file=$(ls "$dest/node-ipk/${package}_"*.ipk 2>/dev/null | head -n1 || true)
	[ -n "$file" ] || file=$(ls "$BACKUP_ROOT"/*/"node-ipk/${package}_"*.ipk 2>/dev/null | head -n1 || true)
	printf '%s\n' "$file"
}

remove_node_packages() {
	dest=$1
	removed=""
	for package in $(node_packages_from_backup "$dest"); do
		say "removing Node package $package"
		"$OPKG" remove "$package" || return 1
		removed="$removed $package"
	done
	[ -n "$removed" ] || die "no recorded Node packages to remove"
	# opkg must not leave a half-removed package behind.
	for package in $removed; do
		if "$OPKG" list-installed 2>/dev/null | grep -q "^$package "; then
			say "ERROR: package $package is still installed after removal" >&2
			return 1
		fi
	done
}

check_rust_space() {
	ipk=$1
	free_before=$2
	free_after=$(df_free_kb "$OVERLAY_PATH")
	freed=$((free_after - free_before))
	required=$(ipk_installed_kb "$ipk") || die "cannot read Installed-Size from $ipk"
	need_kb=$((required + RESERVE_KB))
	say "overlay free before Node removal: ${free_before} KiB"
	say "overlay free after Node removal:  ${free_after} KiB (freed ${freed} KiB)"
	say "Rust install requires:            ${required} KiB + ${RESERVE_KB} KiB reserve"
	[ "$free_after" -ge "$need_kb" ] || die "insufficient overlay after Node removal: ${free_after} KiB < ${need_kb} KiB"
	printf '%s\n' "$free_after" > "$BACKUP_ROOT/.overlay-after-remove"
	printf '%s\n' "$freed" > "$BACKUP_ROOT/.overlay-freed"
}

install_rust() {
	ipk=$1
	[ -f "$ipk" ] || die "Rust ipk missing: $ipk"
	if [ -n "${Z2M_RUST_SHA256:-}" ]; then
		actual=$(sha256sum "$ipk" | awk '{print $1}')
		[ "$actual" = "$Z2M_RUST_SHA256" ] || die "Rust ipk SHA-256 mismatch: $actual"
	fi
	sha256sum "$ipk" | tee "$BACKUP_ROOT/rust-installed.sha256"
	"$OPKG" install --force-reinstall "$ipk"
}

install_node_packages() {
	dest=$1
	files=""
	required=0
	missing=""
	for package in $(node_packages_from_backup "$dest"); do
		file=$(node_ipk_for "$package" "$dest")
		[ -n "$file" ] || {
			missing="$missing $package"
			continue
		}
		size=$(ipk_installed_kb "$file") || die "cannot read Installed-Size from $file"
		required=$((required + size))
		files="$files $file"
	done
	[ -z "$missing" ] || die "backup is missing Node ipk(s):$missing"
	[ -n "$files" ] || die "no Node ipks recorded in backup"
	free=$(df_free_kb "$OVERLAY_PATH")
	need=$((required + RESERVE_KB))
	say "Node rollback needs ${required} KiB + ${RESERVE_KB} KiB reserve; free ${free} KiB"
	[ "$free" -ge "$need" ] || die "insufficient overlay for Node rollback: ${free} KiB < ${need} KiB"
	# shellcheck disable=SC2086
	"$OPKG" install --force-reinstall $files
}

restore_data() {
	dest=$1
	verify_backup "$dest"
	tar -C "${SYSROOT:-/}" -xzf "$dest/data.tar.gz"
}

latest_backup() {
	ls -1d "$BACKUP_ROOT"/zigbee2mqtt-node-* 2>/dev/null | sort | tail -n1
}

verify_backup() {
	dest=$1
	[ -f "$dest/SHA256SUMS" ] || die "backup has no SHA256SUMS"
	[ -f "$dest/CONFIRMED" ] || die "backup is not CONFIRMED"
	(cd "$dest" && sha256sum -c SHA256SUMS >/dev/null) || die "backup checksum verification failed"
}

verify_node_ipks() {
	dest=$1
	missing=""
	for package in $(node_packages_from_backup "$dest"); do
		[ -n "$(node_ipk_for "$package" "$dest")" ] || missing="$missing $package"
	done
	[ -z "$missing" ] || die "backup is missing Node ipk(s):$missing"
}

rollback_internal() {
	dest=$1
	restore_copy=$2
	verify_backup "$dest"
	say "stopping Rust"
	[ -x "$INITD_DIR/$RUST_SERVICE" ] && "$INITD_DIR/$RUST_SERVICE" stop || true
	[ -x "$INITD_DIR/$RUST_SERVICE" ] && "$INITD_DIR/$RUST_SERVICE" disable || true
	wait_port_release
	if [ "$restore_copy" = 1 ]; then
		say "restoring pre-migration data"
		restore_data "$dest"
	fi
	install_node_packages "$dest"
	[ -x "$INITD_DIR/$NODE_SERVICE" ] || die "Node init script missing after restore"
	"$INITD_DIR/$NODE_SERVICE" enable
	start_bridge_watch
	"$INITD_DIR/$NODE_SERVICE" start
	wait_port_owner_matching node
	wait_bridge_online
	say "rollback verified: Node owns the port and published a fresh bridge/state=online"
	say "no commissioning/NV operation was executed"
}

APPLY_ACTIVE=0
APPLY_BACKUP=""

apply_failure() {
	status=$?
	trap - EXIT INT TERM
	if [ "$APPLY_ACTIVE" != 1 ]; then
		exit "$status"
	fi
	APPLY_ACTIVE=0
	say "apply failed (status $status); attempting automatic rollback from $APPLY_BACKUP"
	if ( trap - EXIT INT TERM; rollback_internal "$APPLY_BACKUP" 1 ); then
		say "AUTOMATIC ROLLBACK OK"
	else
		say "AUTOMATIC ROLLBACK FAILED; manual recovery is required"
		say "use: z2m-migrate.sh rollback --restore-data after fixing space/network"
	fi
	exit "$status"
}

preflight() {
	require_backup_root
	need sha256sum
	need tar
	need "$DF"
	need "$OPKG"
	need "$MOSQUITTO_SUB"
	need "$MOSQUITTO_PUB"
	command -v "$FUSER" >/dev/null 2>&1 || command -v lsof >/dev/null 2>&1 || die "missing fuser/lsof"
	[ -d "$DATA_DIR" ] || die "data dir missing: $DATA_DIR"
	[ -f "$DATA_DIR/configuration.yaml" ] || die "configuration.yaml missing"
	port=$(port_path)
	[ -n "${port:-}" ] || die "no serial port in configuration.yaml"
	[ -e "$port" ] || die "serial port does not exist: $port"
	owners=$(port_owner)
	[ -n "$owners" ] || die "no process currently owns $port; run preflight while Node is serving"
	for pid in $owners; do
		process_name "$pid" | grep -qi node || die "port $port owner is not Node: $(process_name "$pid")"
	done
	[ -z "${RUST_IPK:-}" ] || [ -f "$RUST_IPK" ] || die "Rust ipk missing: $RUST_IPK"
	free_kb=$(df_free_kb "$BACKUP_ROOT")
	[ "$free_kb" -ge 16384 ] || die "backup filesystem has only ${free_kb} KiB free"
	overlay_kb=$(df_free_kb "$OVERLAY_PATH")
	say "data dir: $DATA_DIR"
	say "serial port: $port"
	say "port owner: $(for pid in $owners; do printf '%s:%s ' "$pid" "$(process_name "$pid")"; done)"
	say "backup free: ${free_kb} KiB"
	say "overlay free: ${overlay_kb} KiB"
	say "preflight OK"
}

backup() {
	require_backup_root
	need sha256sum
	need tar
	stamp=$(date -u +%Y%m%dT%H%M%SZ)
	dest="$BACKUP_ROOT/zigbee2mqtt-node-$stamp"
	[ ! -e "$dest" ] || die "backup already exists: $dest"
	mkdir -p "$dest"
	paths=""
	root=${SYSROOT:-}
	for path in "$DATA_DIR" "$(sys_path /etc/init.d/$NODE_SERVICE)" "$(sys_path /etc/config/$NODE_SERVICE)" "$(sys_path /etc/opkg/customfeeds.conf)"; do
		[ -e "$path" ] || continue
		relative=${path#"$root"}
		paths="$paths $relative"
	done
	[ -n "$paths" ] || die "nothing to back up"
	# shellcheck disable=SC2086
	tar -C "${SYSROOT:-/}" -czf "$dest/data.tar.gz" $paths
	"$OPKG" list-installed > "$dest/opkg-installed.txt"
	"$OPKG" list > "$dest/opkg-available.txt" 2>/dev/null || true
	if [ -n "${NODE_IPK_DIR:-}" ] && [ -d "$NODE_IPK_DIR" ]; then
		mkdir -p "$dest/node-ipk"
		cp "$NODE_IPK_DIR"/*.ipk "$dest/node-ipk/" 2>/dev/null || true
	fi
	[ -n "${RUST_IPK:-}" ] && [ -f "$RUST_IPK" ] && cp "$RUST_IPK" "$dest/rust.ipk"
	network_identity "$dest/network-identity.txt"
	(
		cd "$dest"
		find . -type f ! -name SHA256SUMS ! -name CONFIRMED -exec sha256sum {} + > SHA256SUMS
		sha256sum -c SHA256SUMS >/dev/null
	)
	printf 'verified %s\n' "$stamp" > "$dest/CONFIRMED"
	say "backup verified: $dest"
	printf '%s\n' "$dest"
}

apply() {
	approved
	require_backup_root
	restore_ipk=${RUST_IPK:-}
	[ -n "$restore_ipk" ] || die "Z2M_RUST_IPK or --rust-ipk is required"
	dest=$(latest_backup)
	[ -n "$dest" ] || die "no verified backup; run backup first"
	verify_backup "$dest"
	verify_node_ipks "$dest"
	preflight
	baseline="$BACKUP_ROOT/network-identity.before"
	network_identity "$baseline"

	APPLY_BACKUP=$dest
	APPLY_ACTIVE=1
	trap apply_failure EXIT INT TERM

	say "stopping and disabling Node service"
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" stop || true
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" disable || true
	while service_running "$NODE_SERVICE"; do sleep 1; done
	wait_port_release

	free_before=$(df_free_kb "$OVERLAY_PATH")
	say "removing recorded Node packages after confirmed backup"
	remove_node_packages "$dest" || die "Node package removal failed"
	check_rust_space "$restore_ipk" "$free_before"

	install_rust "$restore_ipk"
	[ -x "$INITD_DIR/$RUST_SERVICE" ] || die "Rust init script missing after install"
	"$INITD_DIR/$RUST_SERVICE" enable
	start_bridge_watch
	"$INITD_DIR/$RUST_SERVICE" start
	wait_port_owner_matching zigbee2mqtt-rs
	wait_bridge_online

	after="$BACKUP_ROOT/network-identity.after"
	network_identity "$after"
	grep -q '^config_sha256' "$after" || die "post-migration config hash missing"
	if ! grep -v '^state_sha256' "$baseline" > "$BACKUP_ROOT/.identity.before" ||
		! grep -v '^state_sha256' "$after" > "$BACKUP_ROOT/.identity.after" ||
		! cmp -s "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"; then
		rm -f "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"
		die "network/config identity changed during migration"
	fi
	rm -f "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"
	if service_running "$NODE_SERVICE"; then
		die "Node service reappeared after migration"
	fi
	APPLY_ACTIVE=0
	trap - EXIT INT TERM
	say "migration OK; Rust owns the port and published fresh bridge/state=online"
	say "backup: $dest"
}

rollback() {
	approved
	require_backup_root
	dest=$(latest_backup)
	[ -n "$dest" ] || die "no verified backup"
	restore_copy=0
	for argument in "$@"; do
		[ "$argument" = "--restore-data" ] && restore_copy=1
	done
	rollback_internal "$dest" "$restore_copy"
}

status() {
	port=$(port_path)
	say "port: ${port:-unknown}"
	for pid in $(port_owner); do say "owner $pid: $(process_name "$pid")"; done
	say "node: $(service_running "$NODE_SERVICE" && echo running || echo stopped)"
	say "rust: $(service_running "$RUST_SERVICE" && echo running || echo stopped)"
}

command=${1:-}
[ $# -gt 0 ] && shift || true
case "$command" in
	preflight) preflight ;;
	backup) backup ;;
	apply)
		for argument in "$@"; do
			case "$argument" in
				--rust-ipk) : ;;
				*) [ -f "$argument" ] && RUST_IPK=$argument ;;
			esac
		done
		apply
		;;
	rollback) rollback "$@" ;;
	status) status ;;
	*) die "usage: $0 preflight|backup|apply --rust-ipk <ipk>|rollback [--restore-data]|status" ;;
esac
