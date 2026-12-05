#!/usr/bin/env bash
# Scaffold a module: copies a template crate to crates/oqo-mod-<name>, renames it,
# and registers it in crates/oqo-modules (Cargo.toml + lib.rs) so the app
# (`just run --module <name>`, `--shape <name>`/`--play <name>`) and the harness
# (`just module <name>`, `just check`) pick it up.
#   new-module.sh <name>                     voiced instrument (crates/oqo-mod-template)
#   new-module.sh <name> --kind sequencer    sequencer (crates/oqo-mod-template-seq)
#   new-module.sh <name> --kind modulator    modulator (crates/oqo-mod-template-mod)
#   new-module.sh <name> --kind effect --slot colour|space|glue
#                                            effect (crates/oqo-mod-template-fx); the slot is required:
#                                            where it sits in the chain is part of what it is
# See docs/writing-modules.md.
set -euo pipefail

usage="usage: new-module.sh <name> [--kind instrument|sequencer|modulator|effect] [--slot colour|space|glue]   (name: lowercase letters/digits, e.g. pluck; --slot is required for effects)"
name=${1:?$usage}
shift
kind=instrument
slot=
while (($#)); do
    case $1 in
    --kind) kind=${2:?$usage}; shift 2 ;;
    --slot) slot=${2:?$usage}; shift 2 ;;
    *) echo "$usage" >&2; exit 1 ;;
    esac
done
case $kind in
instrument | sequencer | modulator | effect) ;;
*)
    echo "unknown kind '$kind' (instrument, sequencer, modulator or effect)" >&2
    exit 1
    ;;
esac
if [[ $kind == effect ]]; then
    case $slot in
    colour | space | glue) ;;
    "")
        echo "an effect needs --slot colour|space|glue (no default: forgetting it would put a reverb before the space slot):" >&2
        echo "  colour = per track, right after the instrument (drive, filter, chorus)" >&2
        echo "  space  = per track, after colour (delay, reverb: the room, usually a tail)" >&2
        echo "  glue   = the master bus, before the soft clip (compressor, limiter)" >&2
        exit 1
        ;;
    *)
        echo "unknown slot '$slot' (colour, space or glue)" >&2
        exit 1
        ;;
    esac
elif [[ -n $slot ]]; then
    echo "--slot is only for --kind effect" >&2
    exit 1
fi
if ! [[ $name =~ ^[a-z][a-z0-9]{1,15}$ ]]; then
    echo "module name must be 2-16 chars: lowercase letters and digits, starting with a letter (got '$name')" >&2
    exit 1
fi
root=$(git rev-parse --show-toplevel)
case $kind in
sequencer) tpl=template-seq ;;
modulator) tpl=template-mod ;;
effect) tpl=template-fx ;;
*) tpl=template ;;
esac
src="$root/crates/oqo-mod-$tpl"
dst="$root/crates/oqo-mod-$name"
reg="$root/crates/oqo-modules"
[[ "$name" != template && "$name" != tplseq && "$name" != tplmod && "$name" != tplfx ]] || { echo "'$name' is reserved" >&2; exit 1; }
[[ ! -e "$dst" ]] || { echo "$dst already exists" >&2; exit 1; }
grep -q "oqo-mod-$name " "$reg/Cargo.toml" && { echo "$name is already registered" >&2; exit 1; }

upper=$(echo "$name" | tr '[:lower:]' '[:upper:]')
Camel="$(echo "${name:0:1}" | tr '[:lower:]' '[:upper:]')${name:1}"
mkdir -p "$dst/src"
if [[ $kind == sequencer ]]; then
    files="Cargo.toml src/lib.rs src/desc.rs src/seq.rs"
elif [[ $kind == modulator ]]; then
    files="Cargo.toml src/lib.rs src/desc.rs src/modulator.rs"
elif [[ $kind == effect ]]; then
    files="Cargo.toml src/lib.rs src/desc.rs src/fx.rs"
else
    files="Cargo.toml src/lib.rs src/desc.rs src/voice.rs src/view.rs"
fi
for f in $files; do
    perl -pe "
        s/oqo-mod-$tpl/oqo-mod-$name/g;
        s/\"template\"/\"$name\"/g;
        s/\"TEMPLATE\"/\"$upper\"/g;
        s/\"tplseq\"/\"$name\"/g;
        s/\"TPLSEQ\"/\"$upper\"/g;
        s/Template(Voice|View)/$Camel\$1/g;
        s/Tpl(Seq|View)/$Camel\$1/g;
        s/\"tplmod\"/\"$name\"/g;
        s/\"TPLMOD\"/\"$upper\"/g;
        s/Tpl(Modulator|ModView)/$Camel\$1/g;
        s/\"tplfx\"/\"$name\"/g;
        s/\"TPLFX\"/\"$upper\"/g;
        s/Tpl(Fx|FxView)/$Camel\$1/g;
    " "$src/$f" >"$dst/$f"
done
# the template's own header comment describes the template, not the new module
if [[ $kind == sequencer ]]; then
    perl -0pi -e "s{//! The sequencer template:.*?\n\n(mod desc)}{//! $upper: an oqo sequencer. See docs/writing-modules.md.\n//!\n//! Files: \`desc.rs\` (declaration), \`seq.rs\` (the \`Sequencer\` and its view).\n\n\$1}s" "$dst/src/lib.rs"
elif [[ $kind == effect ]]; then
    Slot="$(echo "${slot:0:1}" | tr '[:lower:]' '[:upper:]')${slot:1}"
    perl -pi -e "s/EffectSlot::Colour/EffectSlot::$Slot/" "$dst/src/desc.rs"
    perl -0pi -e "s{//! The effect template:.*?\n\n(mod desc)}{//! $upper: an oqo effect. See docs/writing-modules.md.\n//!\n//! Files: \`desc.rs\` (declaration), \`fx.rs\` (the \`Effect\` and its view).\n\n\$1}s" "$dst/src/lib.rs"
elif [[ $kind == modulator ]]; then
    perl -0pi -e "s{//! The modulator template:.*?\n\n(mod desc)}{//! $upper: an oqo modulator. See docs/writing-modules.md.\n//!\n//! Files: \`desc.rs\` (declaration), \`modulator.rs\` (the \`Modulator\` and its view).\n\n\$1}s" "$dst/src/lib.rs"
else
    perl -0pi -e "s{//! The module template:.*?\n\n(mod desc)}{//! $upper: an oqo module. See docs/writing-modules.md.\n//!\n//! Files: \`desc.rs\` (declaration), \`voice.rs\` (DSP), \`view.rs\` (stage drawing).\n\n\$1}s" "$dst/src/lib.rs"
fi

# register: keep the marker comments in crates/oqo-modules
perl -pi -e "print \"oqo-mod-$name = { path = \\\"../oqo-mod-$name\\\" }\n\" if /# new-module:deps/" "$reg/Cargo.toml"
perl -pi -e "print \"    &oqo_mod_$name::ENTRY,\n\" if m{// new-module:entries}" "$reg/src/lib.rs"

cat <<MSG
created crates/oqo-mod-$name and registered it in crates/oqo-modules

  just module $name            harness report: numbers, PNGs, a WAV to listen to
  first: replace the TODO in desc.rs \`about\` with one plain line for the module picker
         (\`just check\` fails until you do)
MSG
if [[ $kind == effect ]]; then
    cat <<MSG
  just run --$slot $name      play it in the $slot slot (press the slot's number key twice to pick it live)
  (desc.rs says \`slot: EffectSlot::$Slot\`: check that the harness' defaults and the demo suit it)
  edit: crates/oqo-mod-$name/src/{desc,fx}.rs   (guide: docs/writing-modules.md, section Effects)
MSG
elif [[ $kind == modulator ]]; then
    cat <<MSG
  just run --mod1 $name        play it (hold 1 and touch a strip to aim modulator 1); --no-mod empties the slots
  edit: crates/oqo-mod-$name/src/{desc,modulator}.rs   (guide: docs/writing-modules.md, section Modulators)
MSG
elif [[ $kind == sequencer ]]; then
    cat <<MSG
  just run --shape $name       play it in the shape slot (or --play $name); --shape chord --play $name chains
  edit: crates/oqo-mod-$name/src/{desc,seq}.rs   (guide: docs/writing-modules.md, section Sequencers)
MSG
else
    cat <<MSG
  just run --module $name      play it
  edit: crates/oqo-mod-$name/src/{desc,voice,view}.rs   (guide: docs/writing-modules.md)
MSG
fi
