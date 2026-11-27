#!/usr/bin/env bash
# Run inside a disposable distro container with the candidate packages in /dist.
set -euo pipefail
cd /dist
case "${1:?expected deb, rpm or aur}" in
  deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y --no-install-recommends ./*.deb xvfb xauth x11-utils x11-apps libgl1-mesa-dri fonts-dejavu-core
    ;;
  rpm)
    dnf -y install ./*.rpm xorg-x11-server-Xvfb xwininfo xwd xorg-x11-xauth mesa-dri-drivers dejavu-sans-fonts
    ;;
  aur)
    pacman -Syu --needed --noconfirm base-devel sudo xorg-server-xvfb xorg-xauth xorg-xwininfo xorg-xwd mesa ttf-dejavu
    useradd -m builder
    # makepkg invokes pacman through sudo to install the recipe's dependencies.
    echo 'builder ALL=(root) NOPASSWD: /usr/bin/pacman' >/etc/sudoers.d/makepkg
    build_dir=/home/builder/pkg
    install -d -o builder -g builder "$build_dir"
    cp /aur/PKGBUILD "$build_dir/"
    # Seed makepkg's download cache with the draft inputs. The PKGBUILD verifies both hashes.
    pkgver=$(sed -n 's/^pkgver=//p' /aur/PKGBUILD)
    cp ./*.deb "$build_dir/patina-player-$pkgver.deb"
    cp /patina/LICENSE "$build_dir/LICENSE"
    cd "$build_dir"
    runuser -u builder -- makepkg --syncdeps --noconfirm
    pacman -U --noconfirm ./*.pkg.tar.zst
    ;;
  *) exit 2 ;;
esac
command -v patina-player-native
mkdir -p /proof
export LIBGL_ALWAYS_SOFTWARE=1
timeout 45s xvfb-run -a -s '-screen 0 1600x900x24' bash /patina/scripts/xvfb-launch-check.sh "$1"
