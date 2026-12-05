{ pkgs ? import <nixpkgs> {} }:

pkgs.mkShell {
  packages = with pkgs; [ cargo rustc rustfmt clippy gcc ];
  shellHook = ''
    export CARGO_TARGET_DIR="$PWD/target"
  '';
}
