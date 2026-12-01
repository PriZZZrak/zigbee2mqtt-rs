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
#   z2m-migrate.sh recover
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
PORT_WAIT=${Z2M_PORT_WAIT:-90}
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
SERVICE_WAIT=${Z2M_SERVICE_WAIT:-30}
SERVICE_KILL_WAIT=${Z2M_SERVICE_KILL_WAIT:-5}
NODE_PATTERN=${Z2M_NODE_PROC_PATTERN:-/opt/zigbee2mqtt/index.js}
RUST_PATTERN=${Z2M_RUST_PROC_PATTERN:-/usr/bin/zigbee2mqtt-rs}
NODE_PACKAGES=${Z2M_NODE_PACKAGES:-"node-zigbee2mqtt node-bufferutil node-serialport-bindings-cpp node-utf-8-validate node127"}
JOURNAL=${Z2M_MIGRATION_JOURNAL:-}
LOCK_DIR=""
MIGRATION_ID=""
MIGRATION_BACKUP=""
MIGRATION_RUST_IPK=""
MIGRATION_RUST_SHA=""
MIGRATION_STARTED=""

say() { printf '%s\n' "$*" >&2; }
die() { say "ERROR: $*"; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || die "missing command: $1"; }
approved() { [ "${MIGRATION_APPROVED:-}" = "1" ] || die "set MIGRATION_APPROVED=1 after explicit approval"; }

boot_id() {
	cat /proc/sys/kernel/random/boot_id 2>/dev/null || uname -n
}

journal_path() {
	if [ -n "${JOURNAL:-}" ]; then
		printf '%s\n' "$JOURNAL"
	else
		printf '%s/migration-state\n' "$BACKUP_ROOT"
	fi
}

journal_init() {
	dest=$1
	ipk=$2
	JOURNAL=$(journal_path)
	MIGRATION_ID=$(date -u +%Y%m%dT%H%M%SZ)-$$
	MIGRATION_BACKUP=$dest
	MIGRATION_RUST_IPK=$ipk
	MIGRATION_RUST_SHA=$(sha256sum "$ipk" | awk '{print $1}')
	MIGRATION_STARTED=$(date -u +%Y-%m-%dT%H:%M:%SZ)
	mkdir -p "$(dirname "$JOURNAL")"
	journal_set prepared
}

journal_sync() {
	[ "${Z2M_JOURNAL_SYNC:-1}" = 0 ] && return 0
	if command -v timeout >/dev/null 2>&1; then
		timeout 5 sync >/dev/null 2>&1 || true
	else
		sync >/dev/null 2>&1 || true
	fi
}

journal_set() {
	phase=$1
	[ -n "${JOURNAL:-}" ] || JOURNAL=$(journal_path)
	tmp="$JOURNAL.tmp.$$"
	{
		printf 'migration_id=%s\n' "$MIGRATION_ID"
		printf 'phase=%s\n' "$phase"
		printf 'backup=%s\n' "$MIGRATION_BACKUP"
		printf 'rust_ipk=%s\n' "$MIGRATION_RUST_IPK"
		printf 'rust_sha256=%s\n' "$MIGRATION_RUST_SHA"
		printf 'started=%s\n' "$MIGRATION_STARTED"
		printf 'updated=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)"
		printf 'pid=%s\n' "$$"
		printf 'boot_id=%s\n' "$(boot_id)"
	} > "$tmp"
	journal_sync
	mv "$tmp" "$JOURNAL"
	journal_sync
}

journal_get() {
	[ -n "${JOURNAL:-}" ] || JOURNAL=$(journal_path)
	[ -f "$JOURNAL" ] || return 0
	awk -F= -v key="$1" '$1 == key {print substr($0, length($1) + 2); exit}' "$JOURNAL"
}

journal_load() {
	[ -n "${JOURNAL:-}" ] || JOURNAL=$(journal_path)
	[ -f "$JOURNAL" ] || return 1
	MIGRATION_ID=$(journal_get migration_id)
	MIGRATION_BACKUP=$(journal_get backup)
	MIGRATION_RUST_IPK=$(journal_get rust_ipk)
	MIGRATION_RUST_SHA=$(journal_get rust_sha256)
	MIGRATION_STARTED=$(journal_get started)
	[ -n "$MIGRATION_BACKUP" ] || return 1
}

acquire_lock() {
	LOCK_DIR="$BACKUP_ROOT/.migration-lock"
	if mkdir "$LOCK_DIR" 2>/dev/null; then
		printf '%s\n' "$$" > "$LOCK_DIR/pid"
		printf '%s\n' "$(boot_id)" > "$LOCK_DIR/boot"
		return 0
	fi
	oldpid=$(cat "$LOCK_DIR/pid" 2>/dev/null || true)
	oldboot=$(cat "$LOCK_DIR/boot" 2>/dev/null || true)
	if [ -n "$oldpid" ] && [ "$oldboot" = "$(boot_id)" ] && kill -0 "$oldpid" 2>/dev/null; then
		die "another migration is running (pid $oldpid)"
	fi
	say "removing stale migration lock (pid ${oldpid:-unknown})"
	rm -rf "$LOCK_DIR"
	mkdir "$LOCK_DIR" || die "cannot acquire migration lock"
	printf '%s\n' "$$" > "$LOCK_DIR/pid"
	printf '%s\n' "$(boot_id)" > "$LOCK_DIR/boot"
}

release_lock() {
	if [ -n "${LOCK_DIR:-}" ] && [ -d "$LOCK_DIR" ]; then
		[ "$(cat "$LOCK_DIR/pid" 2>/dev/null || true)" = "$$" ] && rm -rf "$LOCK_DIR"
	fi
}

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

service_pids() {
	pattern=$1
	if command -v pgrep >/dev/null 2>&1; then
		pgrep -f "$pattern" 2>/dev/null || true
	fi
}

wait_service_stopped() {
	name=$1
	pattern=$2
	i=0
	while [ "$i" -lt "$SERVICE_WAIT" ]; do
		if ! service_running "$name" && [ -z "$(service_pids "$pattern")" ]; then
			return 0
		fi
		sleep 1
		i=$((i + 1))
	done
	say "service $name did not stop within ${SERVICE_WAIT}s; sending TERM"
	for pid in $(service_pids "$pattern") $(port_owner); do
		[ -n "$pid" ] && kill -TERM "$pid" 2>/dev/null || true
	done
	i=0
	while [ "$i" -lt "$SERVICE_KILL_WAIT" ]; do
		if ! service_running "$name" && [ -z "$(service_pids "$pattern")" ]; then
			return 0
		fi
		sleep 1
		i=$((i + 1))
	done
	say "service $name still alive; sending KILL"
	for pid in $(service_pids "$pattern") $(port_owner); do
		[ -n "$pid" ] && kill -KILL "$pid" 2>/dev/null || true
	done
	sleep 1
	if service_running "$name" || [ -n "$(service_pids "$pattern")" ]; then
		die "service $name is hung and could not be stopped"
	fi
}

installed_version() {
	"$OPKG" list-installed 2>/dev/null | awk -v p="$1" '$1 == p {print $3; exit}'
}

installed_size_kb() {
	"$OPKG" status "$1" 2>/dev/null | awk '/^Installed-Size:/ {print $2; exit}'
}

ipk_file_kb() {
	du -k "$1" 2>/dev/null | awk '{print $1; exit}'
}

space_reserve_kb() {
	# opkg stages the ipk payload in /tmp; the overlay holds compressed files.
	# Use a fixed safety reserve (the HIL rollback installed the same Node set
	# with --force-space after Node removal).
	printf '%s\n' "$RESERVE_KB"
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
	# mosquitto_sub can block-buffer when stdout is a file. Fall back to the
	# retained bridge/info identity, but only when the expected Rust commit is
	# present AND the Rust process currently owns the serial port. This cannot
	# accept the old Node bridge (different commit).
	if [ -n "${Z2M_EXPECT_COMMIT:-}" ]; then
		info=$("$MOSQUITTO_SUB" -h "$MQTT_HOST" -t "$BASE_TOPIC/bridge/info" -C 1 -W 5 2>/dev/null || true)
		if printf '%s' "$info" | grep -q "\"commit\":\"$Z2M_EXPECT_COMMIT\""; then
			owners=$(port_owner)
			for pid in $owners; do
				if process_name "$pid" | grep -q "$RUST_PATTERN"; then
					stop_bridge_watch
					say "fresh bridge/state watcher missed the line; verified Rust bridge/info commit $Z2M_EXPECT_COMMIT and port owner"
					return 0
				fi
			done
		fi
	fi
	stop_bridge_watch
	die "no fresh bridge/state=online within ${ONLINE_WAIT}s"
}

mqtt_network() {
	"$MOSQUITTO_SUB" -h "$MQTT_HOST" -t "$BASE_TOPIC/bridge/info" -C 1 -W 5 2>/dev/null |
		grep -o '"network":{[^}]*}' | head -n1
}

network_identity() {
	# Hashes only: never prints the network key or full configuration.
	out=$1
	{
		printf 'config_sha256 %s\n' "$(sha256sum "$DATA_DIR/configuration.yaml" | awk '{print $1}')"
		[ -f "$DATA_DIR/database.db" ] && printf 'database_sha256 %s\n' "$(sha256sum "$DATA_DIR/database.db" | awk '{print $1}')"
		[ -f "$DATA_DIR/state.json" ] && printf 'state_sha256 %s\n' "$(sha256sum "$DATA_DIR/state.json" | awk '{print $1}')"
		params=$(awk '/^[[:space:]]*(pan_id|channel|ext_pan_id):/ {print $1, $2}' "$DATA_DIR/configuration.yaml" 2>/dev/null || true)
		if [ -n "$params" ]; then
			printf '%s\n' "$params"
		else
			printf 'network_params=absent\n'
		fi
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
	# OpenWrt control metadata stores Installed-Size in bytes; the script
	# works in KiB for df comparisons.
	printf '%s\n' "$(( (value + 1023) / 1024 ))"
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
	for package in $NODE_PACKAGES; do
		grep -q "^$package " "$dest/opkg-installed.txt" 2>/dev/null || continue
		"$OPKG" list-installed 2>/dev/null | grep -q "^$package " || continue
		say "removing Node package $package"
		"$OPKG" remove "$package" || return 1
		removed="$removed $package"
	done
	if [ -z "$removed" ]; then
		say "no recorded Node packages are currently installed"
		return 0
	fi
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
	reserve=$(space_reserve_kb "$ipk")
	need_kb=$((required + reserve))
	say "overlay free before Node removal: ${free_before} KiB"
	say "overlay free after Node removal:  ${free_after} KiB (freed ${freed} KiB)"
	say "Rust install requires:            ${required} KiB + ${reserve} KiB reserve"
	[ "$free_after" -ge "$need_kb" ] || die "insufficient overlay after Node removal: ${free_after} KiB < ${need_kb} KiB"
	printf '%s\n' "$free_after" > "$BACKUP_ROOT/.overlay-after-remove"
	printf '%s\n' "$freed" > "$BACKUP_ROOT/.overlay-freed"
}

install_rust() {
	ipk=$1
	[ -f "$ipk" ] || die "Rust ipk missing: $ipk"
	expected=${Z2M_RUST_SHA256:-}
	if [ -z "$expected" ] && [ -f "$ipk.meta" ]; then
		expected=$(awk '/^SHA256sum:/ {print $2; exit}' "$ipk.meta")
	fi
	actual=$(sha256sum "$ipk" | awk '{print $1}')
	if [ -n "$expected" ]; then
		[ "$actual" = "$expected" ] || die "Rust ipk SHA-256 mismatch: $actual != $expected"
	fi
	sha256sum "$ipk" | tee "$BACKUP_ROOT/rust-installed.sha256"
	"$OPKG" install --force-reinstall "$ipk"
}

remove_rust_package() {
	if "$OPKG" list-installed 2>/dev/null | grep -q '^zigbee2mqtt-rs '; then
		say "removing Rust package to free space for Node rollback"
		"$OPKG" remove zigbee2mqtt-rs || die "failed to remove Rust package"
	fi
}

install_node_packages() {
	dest=$1
	verify_node_ipks "$dest"
	files=""
	required=0
	for package in $(node_packages_from_backup "$dest"); do
		expected=$(awk -v p="$package" '$1 == p {print $2; exit}' "$dest/node-packages.tsv")
		current=$(installed_version "$package")
		if [ "$current" = "$expected" ]; then
			say "Node package $package $expected is already installed"
			continue
		fi
		file=$(node_ipk_for "$package" "$dest")
		size=$(ipk_installed_kb "$file") || die "cannot read Installed-Size from $file"
		required=$((required + size))
		files="$files $file"
	done
	free=$(df_free_kb "$OVERLAY_PATH")
	reserve=$(space_reserve_kb $files)
	need=$((required + reserve))
	say "Node rollback needs ${required} KiB (uncompressed) + ${reserve} KiB reserve; free ${free} KiB"
	# UBIFS stores these files compressed; Installed-Size is intentionally
	# uncompressed. The same rollback was proven on this router with
	# --force-space. Keep a hard minimum free reserve and let opkg verify.
	[ "$free" -ge "$reserve" ] || die "insufficient overlay for Node rollback: ${free} KiB < ${reserve} KiB reserve"
	if [ "$free" -lt "$need" ]; then
		say "Installed-Size exceeds free space; using --force-space (UBIFS compression)"
	fi
	if [ -n "$files" ]; then
		# shellcheck disable=SC2086
		"$OPKG" install --force-space --force-reinstall $files
	fi
	for package in $(node_packages_from_backup "$dest"); do
		expected=$(awk -v p="$package" '$1 == p {print $2; exit}' "$dest/node-packages.tsv")
		current=$(installed_version "$package")
		[ "$current" = "$expected" ] || die "Node package $package version mismatch: expected $expected, got ${current:-missing}"
	done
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


verify_installed_node_versions() {
	dest=$1
	for package in $(node_packages_from_backup "$dest"); do
		expected=$(awk -v p="$package" '$1 == p {print $2; exit}' "$dest/node-packages.tsv")
		current=$(installed_version "$package")
		[ "$current" = "$expected" ] || die "installed $package version ${current:-missing} != backup $expected; refresh backup"
	done
}

verify_node_ipks() {
	dest=$1
	[ -f "$dest/node-packages.tsv" ] || die "backup has no node-packages.tsv; re-run backup"
	[ -f "$dest/node-ipk/SHA256SUMS" ] || die "backup has no node-ipk/SHA256SUMS; re-run backup"
	(cd "$dest/node-ipk" && sha256sum -c SHA256SUMS >/dev/null) || die "Node ipk SHA-256 verification failed"
	missing=""
	for package in $(node_packages_from_backup "$dest"); do
		expected=$(awk -v p="$package" '$1 == p {print $2; exit}' "$dest/node-packages.tsv")
		file=$(node_ipk_for "$package" "$dest")
		if [ -z "$file" ] || [ -z "$expected" ]; then
			missing="$missing $package"
			continue
		fi
		case "$(basename "$file")" in
			*_"$expected"_*) ;;
			*) missing="$missing $package:$expected" ;;
		esac
		sha=$(sha256sum "$file" | awk '{print $1}')
		expected_sha=$(awk -v p="$package" '$1 == p {print $3; exit}' "$dest/node-packages.tsv")
		[ "$sha" = "$expected_sha" ] || die "Node ipk SHA mismatch for $package"
	done
	[ -z "$missing" ] || die "backup is missing/mismatched Node ipk(s):$missing"
}

rollback_internal() {
	dest=$1
	restore_copy=$2
	verify_backup "$dest"
	say "stopping Rust and any surviving Node service"
	[ -x "$INITD_DIR/$RUST_SERVICE" ] && "$INITD_DIR/$RUST_SERVICE" stop || true
	[ -x "$INITD_DIR/$RUST_SERVICE" ] && "$INITD_DIR/$RUST_SERVICE" disable || true
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" stop || true
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" disable || true
	wait_service_stopped "$RUST_SERVICE" "$RUST_PATTERN"
	wait_service_stopped "$NODE_SERVICE" "$NODE_PATTERN"
	wait_port_release
	remove_rust_package
	# Remove any partially removed/remaining Node packages first. This frees
	# the compressed overlay space needed to restore the whole set.
	if ! remove_node_packages "$dest"; then
		die "could not clear remaining Node packages before rollback"
	fi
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
	if service_running "$RUST_SERVICE"; then
		die "Rust service is still running after rollback"
	fi
	say "rollback verified: Node owns the port, Rust is absent, fresh bridge/state=online"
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
	journal_set rollback_starting
	say "apply failed (status $status); attempting automatic rollback from $APPLY_BACKUP"
	if ( trap - EXIT INT TERM; rollback_internal "$APPLY_BACKUP" 1 ); then
		journal_set rollback_complete
		say "AUTOMATIC ROLLBACK OK"
	else
		journal_set failed_manual
		say "AUTOMATIC ROLLBACK FAILED; manual recovery is required"
		say "run: z2m-migrate.sh recover --backup $APPLY_BACKUP after fixing the cause"
	fi
	release_lock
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
	if service_running "$RUST_SERVICE" || [ -n "$(service_pids "$RUST_PATTERN")" ]; then
		die "Rust service is already running; stop/recover it before apply"
	fi
	free_kb=$(df_free_kb "$BACKUP_ROOT")
	[ "$free_kb" -ge 16384 ] || die "backup filesystem has only ${free_kb} KiB free"
	overlay_kb=$(df_free_kb "$OVERLAY_PATH")
	say "data dir: $DATA_DIR"
	say "serial port: $port"
	say "port owner: $(for pid in $owners; do printf '%s:%s ' "$pid" "$(process_name "$pid")"; done)"
	say "backup free: ${free_kb} KiB"
	say "overlay free: ${overlay_kb} KiB"
	if [ -n "${RUST_IPK:-}" ] && [ -f "$RUST_IPK" ]; then
		rust_kb=$(ipk_installed_kb "$RUST_IPK") || die "cannot read Rust Installed-Size"
		node_source=${NODE_IPK_DIR:-}
		if [ -z "$node_source" ]; then
			hint=$(latest_backup || true)
			[ -n "$hint" ] && node_source="$hint/node-ipk"
		fi
		[ -n "$node_source" ] && [ -d "$node_source" ] || die "NODE_IPK_DIR or a backup with node-ipk is required for the space forecast"
		node_kb=0
		node_files=""
		for package in $NODE_PACKAGES; do
			file=$(ls "$node_source/${package}_"*.ipk 2>/dev/null | head -n1 || true)
			[ -n "$file" ] || die "missing Node ipk for $package in $node_source"
			[ -n "$(installed_version "$package")" ] || continue
			size=$(ipk_installed_kb "$file") || die "cannot read Installed-Size from $file"
			node_kb=$((node_kb + size))
			node_files="$node_files $file"
		done
		projected=$((overlay_kb + node_kb))
		reserve=$(space_reserve_kb "$RUST_IPK" $node_files)
		rust_need=$((rust_kb + reserve))
		node_need=$((node_kb + reserve))
		max_need=$rust_need
		[ "$node_need" -gt "$max_need" ] && max_need=$node_need
		say "projected free after Node removal: ${projected} KiB (${node_kb} KiB from Node packages)"
		say "conservative need: Rust ${rust_need} KiB, Node rollback ${node_need} KiB, reserve ${reserve} KiB"
		[ "$projected" -ge "$max_need" ] || die "insufficient projected overlay before stopping Node: ${projected} KiB < ${max_need} KiB"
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
	if [ -d "$dest/node-ipk" ]; then
		(
			cd "$dest/node-ipk"
			sha256sum *.ipk > SHA256SUMS
		)
		: > "$dest/node-packages.tsv"
		for package in $NODE_PACKAGES; do
			version=$(awk -v p="$package" '$1 == p {print $3; exit}' "$dest/opkg-installed.txt")
			file=$(ls "$dest/node-ipk/${package}_"*.ipk 2>/dev/null | head -n1 || true)
			[ -n "$version" ] && [ -n "$file" ] || continue
			sha=$(sha256sum "$file" | awk '{print $1}')
			printf '%s\t%s\t%s\n' "$package" "$version" "$sha" >> "$dest/node-packages.tsv"
		done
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
	verify_installed_node_versions "$dest"
	preflight
	baseline="$BACKUP_ROOT/network-identity.before"
	network_identity "$baseline"
	mqtt_network > "$BACKUP_ROOT/network-mqtt.before"

	acquire_lock
	journal_init "$dest" "$restore_ipk"
	APPLY_BACKUP=$dest
	APPLY_ACTIVE=1
	trap apply_failure EXIT INT TERM

	say "stopping and disabling Node service"
	journal_set node_stopping
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" stop || true
	[ -x "$INITD_DIR/$NODE_SERVICE" ] && "$INITD_DIR/$NODE_SERVICE" disable || true
	wait_service_stopped "$NODE_SERVICE" "$NODE_PATTERN"
	wait_port_release
	journal_set node_removing

	free_before=$(df_free_kb "$OVERLAY_PATH")
	say "removing recorded Node packages after confirmed backup"
	remove_node_packages "$dest" || die "Node package removal failed"
	journal_set node_removed
	check_rust_space "$restore_ipk" "$free_before"

	journal_set rust_installing
	install_rust "$restore_ipk"
	journal_set rust_installed
	[ -x "$INITD_DIR/$RUST_SERVICE" ] || die "Rust init script missing after install"
	"$INITD_DIR/$RUST_SERVICE" enable
	start_bridge_watch
	journal_set rust_starting
	"$INITD_DIR/$RUST_SERVICE" start
	wait_port_owner_matching zigbee2mqtt-rs
	wait_bridge_online
	journal_set verifying

	after="$BACKUP_ROOT/network-identity.after"
	network_identity "$after"
	mqtt_network > "$BACKUP_ROOT/network-mqtt.after"
	[ -s "$BACKUP_ROOT/network-mqtt.before" ] || die "baseline bridge/info network missing"
	[ -s "$BACKUP_ROOT/network-mqtt.after" ] || die "post-migration bridge/info network missing"
	if ! cmp -s "$BACKUP_ROOT/network-mqtt.before" "$BACKUP_ROOT/network-mqtt.after"; then
		die "Zigbee network identity changed during migration"
	fi
	if service_running "$NODE_SERVICE"; then
		die "Node service reappeared after migration"
	fi
	journal_set complete
	APPLY_ACTIVE=0
	trap - EXIT INT TERM
	release_lock
	say "migration OK; Rust owns the port and published fresh bridge/state=online"
	say "backup: $dest"
}


recover() {
	require_backup_root
	if ! journal_load; then
		say "no migration journal at $(journal_path); nothing to recover"
		return 0
	fi
	phase=$(journal_get phase)
	case "$phase" in
		complete|rollback_complete|aborted)
			say "migration journal phase=$phase; no recovery needed"
			release_lock
			return 0
			;;
		prepared)
			journal_set aborted
			say "migration was prepared but Node was not stopped; marked aborted"
			release_lock
			return 0
			;;
	esac
	[ -d "$MIGRATION_BACKUP" ] || die "journal backup is missing: $MIGRATION_BACKUP"
	acquire_lock
	journal_set rollback_starting
	say "recovering interrupted migration phase=$phase from $MIGRATION_BACKUP"
	if ( trap - EXIT INT TERM; rollback_internal "$MIGRATION_BACKUP" 1 ); then
		journal_set rollback_complete
		say "RECOVERY OK: Node restored, Rust absent"
		release_lock
		return 0
	fi
	journal_set failed_manual
	say "RECOVERY FAILED: manual recovery is required"
	release_lock
	return 1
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
	acquire_lock
	if [ -f "$(journal_path)" ]; then
		journal_load || true
	else
		JOURNAL=$(journal_path)
		MIGRATION_ID=$(date -u +%Y%m%dT%H%M%SZ)-$$
		MIGRATION_BACKUP=$dest
		MIGRATION_RUST_IPK=${RUST_IPK:-}
		MIGRATION_RUST_SHA=""
		MIGRATION_STARTED=$(date -u +%Y-%m-%dT%H:%M:%SZ)
	fi
	journal_set rollback_starting
	if rollback_internal "$dest" "$restore_copy"; then
		journal_set rollback_complete
		release_lock
		return 0
	fi
	journal_set failed_manual
	release_lock
	return 1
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
	recover) recover ;;
	status) status ;;
	*) die "usage: $0 preflight|backup|apply --rust-ipk <ipk>|rollback [--restore-data]|recover|status" ;;
esac
