{
  description = "zigbee2mqtt written in Rust";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      packages = forAllSystems (pkgs: rec {
        zigbee2mqtt-rs = pkgs.callPackage ./nix/package.nix { };
        default = zigbee2mqtt-rs;
      });

      overlays.default = final: _prev: {
        zigbee2mqtt-rs = final.callPackage ./nix/package.nix { };
      };

      nixosModules.default = import ./nix/module.nix self;

      checks = forAllSystems (pkgs: {
        nixos = import ./nix/test.nix self pkgs;
      });

      devShells = forAllSystems (pkgs: {
        default = pkgs.mkShell {
          inputsFrom = [ self.packages.${pkgs.stdenv.hostPlatform.system}.default ];
          packages = with pkgs; [
            clippy
            rustfmt
            rust-analyzer
            cargo-nextest
            cargo-llvm-cov
          ];
        };
      });
    };
}
