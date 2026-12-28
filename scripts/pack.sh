#!/bin/sh
# Packs the programs of a release: pack.sh VERSION FOLDER OUT
# FOLDER holds one folder per system, such as windows-x64/rcode.exe. LICENSES.txt has to exist already.
set -eu
version=$1 from=$2 out=$(mkdir -p "$3" && cd "$3" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for system in "$from"/*/; do
    name=rcode-$version-$(basename "$system")
    mkdir "$work/$name"
    cp "$system"/rcode* LICENSE THIRD-PARTY.md CHANGELOG.md "$work/$name"
    cat LICENSES.txt ui/fonts/OFL-*.txt > "$work/$name/LICENSES.txt"
    chmod +x "$work/$name"/rcode*
    case $name in
        *windows*) (cd "$work" && zip -qr "$out/$name.zip" "$name") ;;
        *) tar -czf "$out/$name.tar.gz" -C "$work" "$name" ;;
    esac
done
(cd "$out" && sha256sum rcode-* > SHA256SUMS && cat SHA256SUMS)
