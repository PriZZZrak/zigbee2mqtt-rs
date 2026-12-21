# The zigbee2mqtt-rs binary with zigbee2mqtt's web UI (windfront) and settings schema, laid out
# like the Docker image: `assets` next to the executable, where the program looks by default.
{
  lib,
  rustPlatform,
  fetchurl,
}:
let
  manifest = (lib.importTOML ../Cargo.toml).package;

  # GPL-3.0 zigbee2mqtt artifacts, fetched at build time like scripts/fetch-assets.sh does
  # (the versions are the ones zigbee2mqtt-rs emulates)
  windfront = fetchurl {
    url = "https://registry.npmjs.org/zigbee2mqtt-windfront/-/zigbee2mqtt-windfront-2.15.5.tgz";
    hash = "sha256-Jf15kMQ1y64/X1upBToaW4VsA2htPaLKnfI4Iks7DlY=";
  };
  zigbee2mqtt = fetchurl {
    url = "https://registry.npmjs.org/zigbee2mqtt/-/zigbee2mqtt-2.14.4.tgz";
    hash = "sha256-n0e0xtPCFkV4JgpaNK9LbTp8E9Vmo+7DvlYJNurvwQI=";
  };
in
rustPlatform.buildRustPackage {
  pname = "zigbee2mqtt-rs";
  inherit (manifest) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      ../src
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  cargoBuildFlags = [
    "--bin"
    "zigbee2mqtt-rs"
  ];
  # the tests start simulated coordinators and servers: run them with cargo nextest instead
  doCheck = false;

  # the release profile of the Docker image (see Dockerfile)
  env = {
    CARGO_PROFILE_RELEASE_LTO = "true";
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "1";
    CARGO_PROFILE_RELEASE_OPT_LEVEL = "s";
  };

  postInstall = ''
    libexec=$out/libexec/zigbee2mqtt-rs
    mkdir -p $libexec/assets
    mv $out/bin/zigbee2mqtt-rs $libexec/
    ln -s $libexec/zigbee2mqtt-rs $out/bin/zigbee2mqtt-rs

    tar xzf ${windfront} -C $TMPDIR package/dist
    cp -r $TMPDIR/package/dist $libexec/assets/frontend
    tar xzf ${zigbee2mqtt} -C $TMPDIR package/dist/util/settings.schema.json
    cp $TMPDIR/package/dist/util/settings.schema.json $libexec/assets/
  '';

  meta = {
    description = "zigbee2mqtt written in Rust";
    homepage = "https://founek2.github.io/zigbee2mqtt-rs/";
    # zigbee2mqtt-rs is MIT; the bundled web UI and settings schema are zigbee2mqtt's (GPL-3.0)
    license = with lib.licenses; [
      mit
      gpl3Only
    ];
    mainProgram = "zigbee2mqtt-rs";
    platforms = lib.platforms.linux;
  };
}
