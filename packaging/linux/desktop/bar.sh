#!/bin/sh
# Puts the widget of GearApp on the bar of a desktop and takes it off again. The widgets stay beside this file, where GearApp is
# installed, and the desktop is only pointed there: an update of the app replaces them, and no copy gets old.
#   add noctalia|plasma|gnome|cinnamon    for src/app/bar.blood; says on stderr why not
#   reload                                after an update, for AppRun: has the ones in use read anew
#   remove                                before GearApp is uninstalled, for AppRun
# `reload` and `remove` only touch what points to this very folder.
set -u
here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
plasmoid=io.github.dino_vn.gearapp
uuid=gearapp@dino-vn.github.io
plasma_link=$data/plasma/plasmoids/$plasmoid
gnome_link=$data/gnome-shell/extensions/$uuid
cinnamon_link=$data/cinnamon/applets/$uuid

fail() { echo "$1" >&2; exit 1; }

# point LINK FOLDER. What is there and is no link belongs to somebody else.
point() {
  [ -L "$1" ] || [ ! -e "$1" ] || fail "$1 is there already"
  mkdir -p "$(dirname "$1")" && ln -sfn "$2" "$1" || fail "cannot write to $1"
}
ours() { [ "$(readlink "$1" 2>/dev/null)" = "$2" ]; }

plasma() {
  dbus-send --session --print-reply --reply-timeout=10000 --dest=org.kde.plasmashell /PlasmaShell org.kde.PlasmaShell.evaluateScript "string:$1"
}

# A list of strings of gsettings, one per line, and back.
list() { gsettings get "$1" "$2" | sed -e 's/^@as //' | tr -d "[]' " | tr ',' '\n' | sed '/^$/d'; }
put() { gsettings set "$1" "$2" "[$(sed -e "s/.*/'&'/" | paste -sd, -)]"; }

in_noctalia() { noctalia msg plugins source list 2>/dev/null | grep -qxF "gearapp path $here/noctalia"; }

case ${1:-} in
  add)
    case ${2:-} in
      noctalia)
        in_noctalia || noctalia msg plugins source add gearapp path "$here/noctalia" >&2 || exit 1
        noctalia msg plugins enable gearapp/gearapp >&2 || exit 1
        # Where it goes on the bar is chosen there.
        noctalia msg settings-open bar >/dev/null 2>&1 || true ;;
      plasma)
        point "$plasma_link" "$here/plasma/$plasmoid"
        said=$(plasma "
          var on = false, all = panels();
          for (var i = 0; i < all.length; i++) if (all[i].widgets('$plasmoid').length) on = true;
          if (!on && all.length) {
            var panel = all[0];
            for (var i = 0; i < all.length; i++) if (all[i].widgets('org.kde.plasma.systemtray').length) { panel = all[i]; break; }
            var widget = panel.addWidget('$plasmoid');
            var trays = panel.widgets('org.kde.plasma.systemtray');
            if (widget && trays.length) widget.index = trays[0].index;
            on = !!widget;
          }
          print(on ? 'added' : 'no panel');" 2>&1)
        case $said in *'"added'*) ;; *) fail "Plasma: $said" ;; esac ;;
      gnome)
        point "$gnome_link" "$here/gnome/$uuid"
        # GNOME looks for new extensions when a session starts, so `gnome-extensions enable` would not find it yet.
        schema=org.gnome.shell
        { list $schema enabled-extensions | grep -vxF "$uuid"; echo "$uuid"; } | put $schema enabled-extensions || exit 1
        list $schema disabled-extensions | grep -vxF "$uuid" | put $schema disabled-extensions || exit 1
        gsettings set $schema disable-user-extensions false || exit 1 ;;
      cinnamon)
        point "$cinnamon_link" "$here/cinnamon/$uuid"
        schema=org.cinnamon
        if ! list $schema enabled-applets | grep -qF ":$uuid:"; then
          id=$(gsettings get $schema next-applet-id | tr -dc '0-9 ' | awk '{print $NF}')
          panel=$(list $schema enabled-applets | sed -n 's/^\(panel[0-9]*\):right:.*/\1/p' | head -n 1)
          { list $schema enabled-applets; echo "${panel:-panel1}:right:0:$uuid:${id:-900}"; } | put $schema enabled-applets || exit 1
          gsettings set $schema next-applet-id $((${id:-900} + 1)) || exit 1
        fi ;;
      *) fail "not a desktop with a widget: ${2:-}" ;;
    esac ;;
  reload)
    # Noctalia: "update" does nothing for a folder. Plasma and GNOME read the new files when the next session starts.
    if in_noctalia && noctalia msg plugins list 2>/dev/null | grep -q '^gearapp/gearapp .* enabled$'; then
      noctalia msg plugins disable gearapp/gearapp >/dev/null 2>&1
      noctalia msg plugins enable gearapp/gearapp >/dev/null 2>&1
    fi
    if ours "$cinnamon_link" "$here/cinnamon/$uuid"; then
      dbus-send --session --dest=org.Cinnamon /org/Cinnamon org.Cinnamon.ReloadXlet "string:$uuid" string:APPLET 2>/dev/null
    fi
    exit 0 ;;
  remove)
    if in_noctalia; then
      noctalia msg plugins disable gearapp/gearapp >/dev/null 2>&1
      noctalia msg plugins source remove gearapp >/dev/null 2>&1
    fi
    if ours "$plasma_link" "$here/plasma/$plasmoid"; then
      plasma "var all = panels().concat(desktops()); for (var i = 0; i < all.length; i++) all[i].widgets('$plasmoid').forEach(function (w) { w.remove(); });" >/dev/null 2>&1
      rm -f "$plasma_link"
    fi
    if ours "$gnome_link" "$here/gnome/$uuid"; then
      list org.gnome.shell enabled-extensions | grep -vxF "$uuid" | put org.gnome.shell enabled-extensions
      rm -f "$gnome_link"
    fi
    if ours "$cinnamon_link" "$here/cinnamon/$uuid"; then
      list org.cinnamon enabled-applets | grep -vF ":$uuid:" | put org.cinnamon enabled-applets
      rm -f "$cinnamon_link"
    fi
    exit 0 ;;
  *) fail "add, reload or remove" ;;
esac
