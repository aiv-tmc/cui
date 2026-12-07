{
  description = "CUI — Colibry User Interface, standalone Rust UI toolkit";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;

      packageFor = system:
        let pkgs = nixpkgs.legacyPackages.${system};
        in pkgs.rustPlatform.buildRustPackage {
          pname = "cui";
          version = "1.42.0";
          src = self;
          cargoLock.lockFile = ./Cargo.lock;
          meta = {
            description = "Colibry User Interface core library";
            homepage = "https://github.com/aiv-tmc/cui";
            license = pkgs.lib.licenses.asl20;
            platforms = systems;
          };
        };

      sdkFor = system:
        let pkgs = nixpkgs.legacyPackages.${system};
        in pkgs.stdenvNoCC.mkDerivation {
          pname = "cui-sdk";
          version = "1.42.0";
          src = self;
          dontBuild = true;
          installPhase = ''
            runHook preInstall
            mkdir -p $out/share/cui
            cp -r Cargo.toml Cargo.lock README.md LICENSE src crates docs examples scripts flake.nix install.sh $out/share/cui/
            runHook postInstall
          '';
          meta = {
            description = "Colibry User Interface Rust SDK and documentation";
            homepage = "https://github.com/aiv-tmc/cui";
            license = pkgs.lib.licenses.asl20;
            platforms = systems;
          };
        };

      testFor = system:
        let pkgs = nixpkgs.legacyPackages.${system};
        in pkgs.rustPlatform.buildRustPackage {
          pname = "cui-tests";
          version = "1.42.0";
          src = self;
          cargoRoot = ".";
          cargoLock.lockFile = ./Cargo.lock;
          doCheck = true;
        };
    in {
      packages = forAllSystems (system: {
        cui = packageFor system;
        cui-sdk = sdkFor system;
        default = sdkFor system;
      });

      checks = forAllSystems (system: {
        cui-tests = testFor system;
      });

      devShells = forAllSystems (system:
        let pkgs = nixpkgs.legacyPackages.${system};
        in {
          default = pkgs.mkShell {
            packages = with pkgs; [
              cargo
              rustc
              rustfmt
              clippy
              rust-analyzer
              nix
              nixfmt-rfc-style
              shellcheck
              jq
            ];
            shellHook = ''
              echo "CUI development shell — Rust + NixOS"
              echo "Run: cargo test --all-features && cargo clippy --all-targets --all-features"
            '';
          };
        });

      nixosModules.default = { config, lib, pkgs, ... }:
        let
          cfg = config.programs.cui;
          sdk = self.packages.${pkgs.system}.cui-sdk;
        in {
          options.programs.cui.enable = lib.mkEnableOption "CUI SDK (Colibry User Interface)";
          config = lib.mkIf cfg.enable {
            environment.systemPackages = [ sdk ];
            environment.variables.CUI_SDK_PATH = "${sdk}/share/cui";
          };
        };
    };
}
