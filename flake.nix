{
  description = "Tomoyo Launcher — ultra-low-memory native Rust desktop launcher & productivity suite";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
      version = "4.3.0";
      releaseArch = {
        x86_64-linux = "x86_64";
        aarch64-linux = "arm64";
      };
      releaseHashes = {
        x86_64-linux = "ce60b22305697b9e82b2d7c4556b73b48880e7b8347f6701cf1ecfc39a353b03";
        aarch64-linux = "7709494a44ce5fb8bbc648d67222d3b473e88135c20ca1573e0b975d4507e8af";
      };
      suiteBins = [
        "tomoyo" "tomoyo-webview-host" "tomoyo-capture" "tomoyo-cli" "tomoyo-plugin-hello"
        "tomoyo-plugin-ocr" "tomoyo-plugin-notes" "tomoyo-plugin-md-editor" "tomoyo-plugin-translate"
        "tomoyo-plugin-capture" "tomoyo-plugin-clipboard" "tomoyo-plugin-winlayout"
        "tomoyo-plugin-ai" "tomoyo-plugin-projects" "tomoyo-plugin-ssh"
      ];
      runtimeLibs = pkgs: with pkgs; [
        stdenv.cc.cc.lib glib glib-networking gsettings-desktop-schemas gtk3 webkitgtk_4_1
        libayatana-appindicator curl libsecret cairo pango fontconfig gdk-pixbuf librsvg
        xorg.libX11 xorg.libXext xorg.libXtst wayland dbus pipewire
      ];
    in
    {
      packages = forAllSystems (system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          tomoyo-bin = pkgs.stdenv.mkDerivation {
            pname = "tomoyo-bin";
            inherit version;
            src = pkgs.fetchurl {
              url = "https://github.com/q871958549/Tomoyo/releases/download/v${version}/Tomoyo-v${version}-linux-${releaseArch.${system}}.tar.gz";
              sha256 = releaseHashes.${system};
            };
            sourceRoot = ".";
            nativeBuildInputs = with pkgs; [ autoPatchelfHook wrapGAppsHook3 ];
            buildInputs = runtimeLibs pkgs;
            dontBuild = true;

            installPhase = ''
              runHook preInstall
              install -dm755 "$out/bin" "$out/lib/tomoyo" "$out/share/tomoyo/plugins" \
                "$out/share/tomoyo/registry" "$out/share/tomoyo/plugin-icons" "$out/share/tomoyo/assets"

              for b in ${nixpkgs.lib.concatStringsSep " " suiteBins}; do
                install -Dm755 "$b" "$out/lib/tomoyo/$b"
                ln -s "../lib/tomoyo/$b" "$out/bin/$b"
              done

              install -Dm644 VERSION "$out/share/tomoyo/VERSION"
              cp -a plugins/. "$out/share/tomoyo/plugins/"
              cp -a registry/. "$out/share/tomoyo/registry/"
              install -Dm644 assets/plugin-icons/*.png "$out/share/tomoyo/plugin-icons/"
              install -Dm644 assets/tomoyo-icon.png assets/tomoyo-icon-transparent.png assets/tomoyo-icon.svg \
                "$out/share/tomoyo/assets/"

              for d in plugins registry plugin-icons assets; do
                ln -s "../../share/tomoyo/$d" "$out/lib/tomoyo/$d"
              done

              install -Dm644 packaging/linux/tomoyo.desktop "$out/share/applications/tomoyo.desktop"
              install -Dm644 assets/tomoyo-icon-transparent.png "$out/share/icons/hicolor/512x512/apps/tomoyo.png"
              install -Dm644 assets/tomoyo-icon-transparent.png "$out/share/icons/hicolor/256x256/apps/tomoyo.png"
              install -Dm644 assets/tomoyo-icon.svg "$out/share/icons/hicolor/scalable/apps/tomoyo.svg"
              install -Dm644 LICENSE-MIT "$out/share/licenses/tomoyo/LICENSE-MIT"
              install -Dm644 LICENSE-APACHE "$out/share/licenses/tomoyo/LICENSE-APACHE"
              runHook postInstall
            '';

            meta = with pkgs.lib; {
              description = "Ultra-low-memory native Rust desktop launcher, clipboard, screenshot, OCR & translator";
              homepage = "https://github.com/q871958549/Tomoyo";
              license = with licenses; [ mit asl20 ];
              platforms = systems;
              mainProgram = "tomoyo";
            };
          };
        in
        {
          inherit tomoyo-bin;
          default = tomoyo-bin;
        });

      apps = forAllSystems (system: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/tomoyo";
        };
      });

      devShells = forAllSystems (system:
        let pkgs = nixpkgs.legacyPackages.${system}; in {
          default = pkgs.mkShell {
            packages = (runtimeLibs pkgs) ++ (with pkgs; [
              rustc cargo clippy rustfmt pkg-config nodejs_22 tesseract weston
            ]);
            LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (runtimeLibs pkgs);
          };
        });
    };
}
