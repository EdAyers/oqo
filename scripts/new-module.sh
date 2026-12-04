#!/usr/bin/env bash
# Scaffold a module: copies crates/oqo-mod-template to crates/oqo-mod-<name>,
# renames it, and registers it in crates/oqo-modules (Cargo.toml + lib.rs) so the
# app (`just run --module <name>`) and the harness (`just module <name>`,
# `just check`) pick it up. Voiced instrument for now; see docs/writing-modules.md.
set -euo pipefail

name=${1:?usage: new-module.sh <name>   (lowercase letters/digits, e.g. pluck)}
if ! [[ $name =~ ^[a-z][a-z0-9]{1,15}$ ]]; then
    echo "module name must be 2-16 chars: lowercase letters and digits, starting with a letter (got '$name')" >&2
    exit 1
fi
root=$(git rev-parse --show-toplevel)
src="$root/crates/oqo-mod-template"
dst="$root/crates/oqo-mod-$name"
reg="$root/crates/oqo-modules"
[[ "$name" != template ]] || { echo "'template' is reserved" >&2; exit 1; }
[[ ! -e "$dst" ]] || { echo "$dst already exists" >&2; exit 1; }
grep -q "oqo-mod-$name " "$reg/Cargo.toml" && { echo "$name is already registered" >&2; exit 1; }

upper=$(echo "$name" | tr '[:lower:]' '[:upper:]')
Camel="$(echo "${name:0:1}" | tr '[:lower:]' '[:upper:]')${name:1}"
mkdir -p "$dst/src"
for f in Cargo.toml src/lib.rs src/desc.rs src/voice.rs src/view.rs; do
    perl -pe "
        s/oqo-mod-template/oqo-mod-$name/g;
        s/\"template\"/\"$name\"/g;
        s/\"TEMPLATE\"/\"$upper\"/g;
        s/Template(Voice|View)/$Camel\$1/g;
    " "$src/$f" >"$dst/$f"
done
# the template's own header comment describes the template, not the new module
perl -0pi -e "s{//! The module template:.*?\n\n(mod desc)}{//! $upper: an oqo module. See docs/writing-modules.md.\n//!\n//! Files: \`desc.rs\` (declaration), \`voice.rs\` (DSP), \`view.rs\` (stage drawing).\n\n\$1}s" "$dst/src/lib.rs"

# register: keep the marker comments in crates/oqo-modules
perl -pi -e "print \"oqo-mod-$name = { path = \\\"../oqo-mod-$name\\\" }\n\" if /# new-module:deps/" "$reg/Cargo.toml"
perl -pi -e "print \"    &oqo_mod_$name::ENTRY,\n\" if m{// new-module:entries}" "$reg/src/lib.rs"

cat <<MSG
created crates/oqo-mod-$name and registered it in crates/oqo-modules

  just module $name            harness report: numbers, PNGs, a WAV to listen to
  just run --module $name      play it
  edit: crates/oqo-mod-$name/src/{desc,voice,view}.rs   (guide: docs/writing-modules.md)
MSG
