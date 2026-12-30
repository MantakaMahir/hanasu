#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml)
target_dir=${CARGO_TARGET_DIR:-target}
package=hanasu-dictation
app_id=com.mantakamahir.hanasu
binary=${1:-$target_dir/release/$package}
case $(readelf -h "$binary" | LC_ALL=C awk -F': *' '/Machine:/ {print $2}') in
  'Advanced Micro Devices X86-64') arch=amd64; file_arch=x64; strip_tool=strip ;;
  AArch64) arch=arm64; file_arch=arm64; strip_tool=aarch64-linux-gnu-strip ;;
  *) exit 2 ;;
esac
if [[ $arch == "$(dpkg --print-architecture)" ]]; then
  strip_tool=strip
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
chmod 755 "$stage"
mkdir -p "$stage/DEBIAN" "$target_dir/packages"
install -Dm755 "$binary" "$stage/usr/bin/$package"
"$strip_tool" --strip-unneeded "$stage/usr/bin/$package"
install -Dm644 "assets/$app_id.desktop" "$stage/usr/share/applications/$app_id.desktop"
install -Dm644 assets/hanasu.svg "$stage/usr/share/icons/hicolor/scalable/apps/$app_id.svg"
doc_dir="$stage/usr/share/doc/$package"
install -Dm644 LICENSE "$doc_dir/copyright"
install -m 644 NOTICE.md THIRD-PARTY-LICENSES.txt ui/fonts/*-OFL.txt "$doc_dir/"

# Let the linked binary set the system library floors for the build distribution.
mkdir "$stage/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$package" "$package" > "$stage/debian/control"
deps=$(cd "$stage" && DEB_HOST_ARCH="$arch" dpkg-shlibdeps -O "-eusr/bin/$package" | sed 's/^shlibs:Depends=//')
rm "$stage/debian/control"
rmdir "$stage/debian"
cat > "$stage/DEBIAN/control" <<EOF
Package: $package
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: MantakaMahir <MantakaMahir@users.noreply.github.com>
Homepage: https://hanasu.gotiq.co/
Conflicts: flow-dictation
Replaces: flow-dictation
Depends: $deps, libayatana-appindicator3-1, ca-certificates, curl, xdg-utils, pulseaudio-utils
Recommends: gnome-keyring, glib-networking, pkexec
Description: Hanasu desktop dictation
 Record with a hold-to-talk shortcut on X11 or from the dashboard on Wayland.
 Turns speech into text on your own computer, or with an OpenAI-compatible
 endpoint you choose.
EOF
dpkg-deb --root-owner-group --build "$stage" "$target_dir/packages/Hanasu-Linux-$file_arch.deb"
