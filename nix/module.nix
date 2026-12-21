# NixOS module: services.zigbee2mqtt-rs. `self` is the flake, for the default package.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.zigbee2mqtt-rs;
  format = pkgs.formats.yaml { };
  configFile = format.generate "configuration.yaml" cfg.settings;
  port = cfg.settings.serial.port or null;
  tools = lib.makeBinPath [
    pkgs.yq-go
    pkgs.coreutils
  ];

  # Writes `settings` into configuration.yaml before each start. The program changes that file
  # itself (friendly names, options and settings changed in the web UI, generated network
  # parameters), so the settings are merged into it rather than replacing it: what `settings`
  # gives wins, everything else stays. A pan_id, ext_pan_id or network_key that `settings` gives
  # as GENERATE never replaces the value generated from it, which would form a new network.
  mergeConfig = pkgs.writeShellScript "zigbee2mqtt-rs-config" ''
    set -euo pipefail
    PATH=${tools}
    config=${lib.escapeShellArg cfg.dataDir}/configuration.yaml
    if [ ! -s "$config" ]; then
      install -m 600 ${configFile} "$config"
      exit 0
    fi
    settings=$(mktemp)
    cp ${configFile} "$settings"
    for key in pan_id ext_pan_id network_key; do
      if [ "$(yq ".advanced.$key == \"GENERATE\"" "$settings")" = true ] \
        && [ "$(yq ".advanced.$key | . != null and . != \"GENERATE\"" "$config")" = true ]; then
        # not yq -i, which calls chown (refused by SystemCallFilter)
        yq "del(.advanced.$key)" "$settings" > "$settings.new"
        mv "$settings.new" "$settings"
      fi
    done
    yq eval-all '. as $doc ireduce ({}; . * $doc)' "$config" "$settings" > "$config.tmp"
    mv "$config.tmp" "$config"
    rm "$settings"
  '';
in
{
  options.services.zigbee2mqtt-rs = {
    enable = lib.mkEnableOption "zigbee2mqtt-rs, zigbee2mqtt written in Rust";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "zigbee2mqtt-rs.packages.\${system}.default";
      description = "The zigbee2mqtt-rs package.";
    };

    dataDir = lib.mkOption {
      type = lib.types.path;
      default = "/var/lib/zigbee2mqtt-rs";
      description = ''
        The data directory: configuration.yaml, database.db, state-v2.json. A zigbee2mqtt data
        directory can be used as it is (set `user` and `group` to its owner).
      '';
    };

    user = lib.mkOption {
      type = lib.types.str;
      default = "zigbee2mqtt-rs";
      description = "The user the service runs as; created when it is the default.";
    };

    group = lib.mkOption {
      type = lib.types.str;
      default = "zigbee2mqtt-rs";
      description = "The group the service runs as; created when it is the default.";
    };

    settings = lib.mkOption {
      type = format.type;
      default = { };
      example = lib.literalExpression ''
        {
          mqtt.server = "mqtt://localhost:1883";
          serial = {
            port = "/dev/serial/by-id/usb-ITead_Sonoff_Zigbee_3.0_USB_Dongle_Plus-if00-port0";
            adapter = "ember";
          };
          frontend.enabled = true;
          homeassistant.enabled = config.services.home-assistant.enable;
          advanced.network_key = "GENERATE";
        }
      '';
      description = ''
        Settings of {file}`configuration.yaml`, in zigbee2mqtt's format (see the
        [settings reference](https://founek2.github.io/zigbee2mqtt-rs/reference/settings)).
        They are merged into the file before each start, so what is changed in the web UI stays
        unless these settings give it. They end up in the Nix store, readable by every user: give
        secrets as references to a file in the data directory, such as
        `mqtt.password = "!secret password"` (read from {file}`secret.yaml`).
      '';
    };

    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [
        "--external-devices"
        "/etc/zigbee2mqtt-rs/devices"
      ];
      description = "Command line options for zigbee2mqtt-rs (`zigbee2mqtt-rs --help`).";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.tmpfiles.settings.zigbee2mqtt-rs.${cfg.dataDir}.d = {
      inherit (cfg) user group;
      mode = "0700";
    };

    systemd.services.zigbee2mqtt-rs = {
      description = "zigbee2mqtt-rs";
      wantedBy = [ "multi-user.target" ];
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      environment.ZIGBEE2MQTT_DATA = cfg.dataDir;
      serviceConfig = {
        ExecStartPre = lib.mkIf (cfg.settings != { }) mergeConfig;
        ExecStart = "${lib.getExe cfg.package} ${lib.escapeShellArgs cfg.extraArgs}";
        User = cfg.user;
        Group = cfg.group;
        WorkingDirectory = cfg.dataDir;
        # it tells systemd when it has started and feeds the watchdog, so a hang restarts it
        Type = "notify";
        WatchdogSec = "60s";
        # a lost coordinator stops the program with an error, like zigbee2mqtt
        Restart = "on-failure";
        RestartSec = 10;

        # hardening
        CapabilityBoundingSet = "";
        DevicePolicy = "closed";
        # the serial port, or (given in configuration.yaml only) any USB or UART serial port
        DeviceAllow =
          if port != null && lib.hasPrefix "/" port then
            [ port ]
          else
            [
              "char-ttyUSB"
              "char-ttyACM"
              "char-ttyAMA"
              "char-ttyS"
            ];
        SupplementaryGroups = [ "dialout" ];
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        NoNewPrivileges = true;
        PrivateDevices = false; # it would hide the serial port
        PrivateTmp = true;
        PrivateUsers = true;
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHome = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible"; # not ProcSubset: bridge/info reads /proc/meminfo, cpuinfo
        ProtectSystem = "strict";
        ReadWritePaths = [ cfg.dataDir ];
        RemoveIPC = true;
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
          "AF_NETLINK"
          "AF_UNIX"
        ];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "~@privileged @resources"
        ];
        UMask = "0077";
      };
    };

    users.users = lib.mkIf (cfg.user == "zigbee2mqtt-rs") {
      zigbee2mqtt-rs = {
        isSystemUser = true;
        inherit (cfg) group;
        home = cfg.dataDir;
      };
    };
    users.groups = lib.mkIf (cfg.group == "zigbee2mqtt-rs") { zigbee2mqtt-rs = { }; };
  };
}
