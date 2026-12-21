# NixOS VM test of the module: `nix flake check` (needs KVM).
self: pkgs:
pkgs.testers.runNixOSTest {
  name = "zigbee2mqtt-rs";

  nodes.machine = {
    imports = [ self.nixosModules.default ];
    services.mosquitto = {
      enable = true;
      listeners = [
        {
          acl = [ "pattern readwrite #" ];
          omitPasswordAuth = true;
          settings.allow_anonymous = true;
        }
      ];
    };
    services.zigbee2mqtt-rs = {
      enable = true;
      # no coordinator in the VM: the API and the web UI only
      extraArgs = [ "--no-adapter" ];
      settings = {
        mqtt.server = "mqtt://localhost:1883";
        frontend.enabled = true;
        advanced.network_key = "GENERATE";
      };
    };
    environment.systemPackages = [
      pkgs.mosquitto
      pkgs.yq-go
    ];
  };

  testScript = ''
    config = "/var/lib/zigbee2mqtt-rs/configuration.yaml"

    machine.wait_for_unit("mosquitto.service")
    machine.wait_for_unit("zigbee2mqtt-rs.service")
    machine.wait_for_open_port(8080)

    # the web UI and the settings schema come with the package
    machine.succeed("curl -sf http://localhost:8080/ | grep -i '<!doctype html'")
    machine.succeed(
        "mosquitto_sub -C 1 -W 10 -t zigbee2mqtt/bridge/info | grep -q config_schema"
    )
    machine.succeed("mosquitto_sub -C 1 -W 10 -t zigbee2mqtt/bridge/state | grep online")

    # what the program wrote (a friendly name, a generated network key) survives a restart,
    # what the settings give is applied again
    machine.succeed("systemctl stop zigbee2mqtt-rs")
    machine.succeed(
        f"yq -i '.devices.\"0x00124b0000000001\".friendly_name = \"lamp\""
        f" | .advanced.network_key = [1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16]"
        f" | .mqtt.server = \"mqtt://elsewhere:1883\"' {config}"
    )
    machine.succeed(f"chown zigbee2mqtt-rs:zigbee2mqtt-rs {config}")
    machine.succeed("systemctl start zigbee2mqtt-rs")
    machine.wait_for_open_port(8080)
    machine.succeed(f"yq -e '.devices.\"0x00124b0000000001\".friendly_name == \"lamp\"' {config}")
    machine.succeed(f"yq -e '.advanced.network_key[15] == 16' {config}")
    machine.succeed(f"yq -e '.mqtt.server == \"mqtt://localhost:1883\"' {config}")
    machine.succeed(f"stat -c %U {config} | grep -x zigbee2mqtt-rs")
  '';
}
