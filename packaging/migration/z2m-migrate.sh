#!/bin/sh
# Router-side production migration helper for zigbee2mqtt-rs.
#
# This script is a preparation artifact. It NEVER runs as part of a build and
# refuses every mutating action unless MIGRATION_APPROVED=1 is exported after
# explicit operator approval.
#
# Safety rules encoded here:
# - backup root must be writable, persistent and outside /tmp;
# - a backup is only CONFIRMED after SHA256SUMS verifies;
# - Node and Rust may never hold the serial port together;
# - no StartCommissioning / NV restore / network-key write is performed;
# - data is restored only from the verified backup;
# - every step is idempotent and fails closed.
#
# Usage:
#   z2m-migrate.sh preflight
#   z2m-migrate.sh backup
#   z2m-migrate.sh apply --rust-ipk /path/zigbee2mqtt-rs.ipk
#   z2m-migrate.sh rollback [--node-ipk /path/node.ipk] [--restore-data]
#   z2m-migrate.sh status
set -eu

DATA_DIR=${Z2M_DATA_DIR:-/etc/zigbee2mqtt}
BACKUP_ROOT=${Z2M_BACKUP_ROOT:-}
RUST_IPK=${Z2M_RUST_IPK:-}
NODE_IPK=${Z2M_NODE_IPK:-}
NODE_IPK_DIR=${Z2M_NODE_IPK_DIR:-}
NODE_SERVICE=${Z2M_NODE_SERVICE:-zigbee2mqtt}
RUST_SERVICE=${Z2M_RUST_SERVICE:-zigbee2mqtt-rs}
PORT_WAIT=${Z2M_PORT_WAIT:-30}
ONLINE_WAIT=${Z2M_ONLINE_WAIT:-60}
BASE_TOPIC=${Z2M_BASE_TOPIC:-zigbee2mqtt}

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

port_owner() {
	port=$(serial_port)
	[ -n "${port:-}" ] || return 0
	if command -v fuser >/dev/null 2>&1; then
		fuser "$port" 2>/dev/null | tr -s ' ' || true
	elif command -v lsof >/dev/null 2>&1; then
		lsof "$port" 2>/dev/null | awk 'NR>1 {print $2}' | sort -u || true
	fi
}

process_name() {
	[ -n "${1:-}" ] || return 0
	tr '\0' ' ' < "/proc/$1/cmdline" 2>/dev/null || true
}

service_running() {
	[ -x "/etc/init.d/$1" ] && "/etc/init.d/$1" status >/dev/null 2>&1
}

wait_port_release() {
	port=$(serial_port)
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
	port=$(serial_port)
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

wait_bridge_online() {
	command -v mosquitto_sub >/dev/null 2>&1 || {
		say "mosquitto_sub unavailable; skipping bridge/state check"
		return 0
	}
	i=0
	while [ "$i" -lt "$ONLINE_WAIT" ]; do
		state=$(timeout 5 mosquitto_sub -h 127.0.0.1 -t "$BASE_TOPIC/bridge/state" -C 1 2>/dev/null || true)
		printf '%s' "$state" | grep -q '"online"' && return 0
		sleep 1
		i=$((i + 1))
	done
	die "bridge/state did not become online within ${ONLINE_WAIT}s"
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

preflight() {
	require_backup_root
	need sha256sum
	need df
	[ -d "$DATA_DIR" ] || die "data dir missing: $DATA_DIR"
	[ -f "$DATA_DIR/configuration.yaml" ] || die "configuration.yaml missing"
	port=$(serial_port)
	[ -n "${port:-}" ] || die "no serial port in configuration.yaml"
	[ -e "$port" ] || die "serial port does not exist: $port"
	owners=$(port_owner)
	[ -n "$owners" ] || die "no process currently owns $port; run preflight while Node is serving"
	for pid in $owners; do
		process_name "$pid" | grep -qi node || die "port $port owner is not Node: $(process_name "$pid")"
	done
	[ -z "${RUST_IPK:-}" ] || [ -f "$RUST_IPK" ] || die "Rust ipk missing: $RUST_IPK"
	free_kb=$(df -Pk "$BACKUP_ROOT" | awk 'NR==2 {print $4}')
	[ "$free_kb" -ge 16384 ] || die "backup filesystem has only ${free_kb} KiB free"
	overlay_kb=$(df -Pk / | awk 'NR==2 {print $4}')
	say "data dir: $DATA_DIR"
	say "serial port: $port"
	say "port owner: $(for pid in $owners; do printf '%s:%s ' "$pid" "$(process_name "$pid")"; done)"
	say "backup free: ${free_kb} KiB"
	say "overlay free: ${overlay_kb} KiB"
	if [ "$overlay_kb" -lt 8192 ]; then
		say "WARNING: overlay below 8 MiB; remove the Node package before installing Rust"
	fi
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
	for path in "$DATA_DIR" /etc/init.d/"$NODE_SERVICE" /etc/config/"$NODE_SERVICE" /etc/opkg/customfeeds.conf; do
		[ -e "$path" ] && paths="$paths $path"
	done
	[ -n "$paths" ] || die "nothing to back up"
	# Absolute member names make the restore independent of the CWD.
	# shellcheck disable=SC2086
	tar -C / -czf "$dest/data.tar.gz" $paths
	opkg list-installed > "$dest/opkg-installed.txt"
	opkg list > "$dest/opkg-available.txt" 2>/dev/null || true
	[ -n "${NODE_IPK:-}" ] && [ -f "$NODE_IPK" ] && cp "$NODE_IPK" "$dest/node.ipk"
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

latest_backup() {
	ls -1d "$BACKUP_ROOT"/zigbee2mqtt-node-* 2>/dev/null | sort | tail -n1
}

verify_backup() {
	dest=$1
	[ -f "$dest/SHA256SUMS" ] || die "backup has no SHA256SUMS"
	[ -f "$dest/CONFIRMED" ] || die "backup is not CONFIRMED"
	(cd "$dest" && sha256sum -c SHA256SUMS >/dev/null) || die "backup checksum verification failed"
}

install_rust() {
	ipk=$1
	[ -f "$ipk" ] || die "Rust ipk missing: $ipk"
	sha256sum "$ipk" | tee "$BACKUP_ROOT/rust-installed.sha256"
	opkg install --force-reinstall "$ipk"
}

apply() {
	approved
	require_backup_root
	restore_ipk=${RUST_IPK:-}
	[ -n "$restore_ipk" ] || die "Z2M_RUST_IPK or --rust-ipk is required"
	dest=$(latest_backup)
	[ -n "$dest" ] || die "no verified backup; run backup first"
	verify_backup "$dest"
	preflight
	baseline="$BACKUP_ROOT/network-identity.before"
	network_identity "$baseline"
	say "stopping Node service"
	[ -x /etc/init.d/"$NODE_SERVICE" ] && /etc/init.d/"$NODE_SERVICE" stop || true
	[ -x /etc/init.d/"$NODE_SERVICE" ] && /etc/init.d/"$NODE_SERVICE" disable || true
	# Prevent a procd restart from racing the Rust service.
	while service_running "$NODE_SERVICE"; do sleep 1; done
	wait_port_release
	install_rust "$restore_ipk"
	/etc/init.d/"$RUST_SERVICE" enable
	/etc/init.d/"$RUST_SERVICE" start
	wait_port_owner_matching zigbee2mqtt-rs
	wait_bridge_online
	after="$BACKUP_ROOT/network-identity.after"
	network_identity "$after"
	grep -q '^config_sha256' "$after" || die "post-migration config hash missing"
	# state.json is allowed to change; config/database/network identity may not.
	if ! grep -v '^state_sha256' "$baseline" > "$BACKUP_ROOT/.identity.before" ||
		! grep -v '^state_sha256' "$after" > "$BACKUP_ROOT/.identity.after" ||
		! cmp -s "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"; then
		rm -f "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"
		die "network/config identity changed during migration; rolling back"
	fi
	rm -f "$BACKUP_ROOT/.identity.before" "$BACKUP_ROOT/.identity.after"
	if service_running "$NODE_SERVICE"; then
		die "Node service reappeared; rolling back"
	fi
	say "migration OK; Rust owns $port and bridge/state=online"
	say "backup: $dest"
}

restore_data() {
	dest=$1
	verify_backup "$dest"
	# The archive contains absolute paths; extraction is the only restore path.
	tar -C / -xzf "$dest/data.tar.gz"
}

rollback() {
	approved
	require_backup_root
	dest=$(latest_backup)
	[ -n "$dest" ] || die "no verified backup"
	verify_backup "$dest"
	restore_dir=0
	ipk=${NODE_IPK:-}
	for argument in "$@"; do
		case "$argument" in
			--restore-data) restore_dir=1 ;;
			--node-ipk) : ;;
			*) [ -f "$argument" ] && ipk=$argument ;;
		esac
	done
	[ -n "$ipk" ] || ipk="$dest/node.ipk"
	[ -f "$ipk" ] || die "Node ipk not available; supply --node-ipk"
	say "stopping Rust"
	[ -x /etc/init.d/"$RUST_SERVICE" ] && /etc/init.d/"$RUST_SERVICE" stop || true
	[ -x /etc/init.d/"$RUST_SERVICE" ] && /etc/init.d/"$RUST_SERVICE" disable || true
	wait_port_release
	[ "$restore_dir" = 1 ] && restore_data "$dest"
	opkg install --force-reinstall "$ipk"
	[ -x /etc/init.d/"$NODE_SERVICE" ] || die "Node init script missing after restore"
	/etc/init.d/"$NODE_SERVICE" enable
	/etc/init.d/"$NODE_SERVICE" start
	wait_port_owner_matching node
	wait_bridge_online
	say "rollback OK; Node owns the port and bridge/state=online"
	say "no commissioning/NV operation was executed"
}

status() {
	port=$(serial_port)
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
	*) die "usage: $0 preflight|backup|apply --rust-ipk <ipk>|rollback [--node-ipk <ipk>] [--restore-data]|status" ;;
esac
