{
  description = "Ask your coding agents in one room and keep the record behind your decision";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      each = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ]
        (system: f nixpkgs.legacyPackages.${system});
    in {
      packages = each (pkgs: {
        default = pkgs.rustPlatform.buildRustPackage {
          pname = "gladsheim";
          version = (fromTOML (builtins.readFile ./Cargo.toml)).package.version;
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          # The sandbox has no checkout to read. "+" marks uncommitted changes, as in build.rs.
          env.GLADSHEIM_BUILD =
            if self ? rev then builtins.substring 0 7 self.rev
            else if self ? dirtyRev then builtins.substring 0 7 self.dirtyRev + "+"
            else "unknown";
          # The nixpkgs hook asks for its own SQLite. Keep the bundled one that
          # the tests and releases use.
          preBuild = "export LIBSQLITE3_SYS_USE_PKG_CONFIG=0";
          # scripts/check.sh runs the tests. They need Git, Python and a terminal.
          doCheck = false;
          meta = {
            homepage = "https://github.com/gyllir/gladsheim";
            license = pkgs.lib.licenses.mpl20;
            mainProgram = "gladsheim";
          };
        };
      });

      devShells = each (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc rustfmt clippy git python3 ];
        };
      });
    };
}
