#!/usr/bin/env python3
"""Brings a user's truekeys.ini up to a newer default, keeping the user's own changes.

  ini_upgrade.py <truekeys.ini> [--default <new default>] [--previous <dir of earlier defaults>]
                 [--dry-run]

The patcher runs this on an existing truekeys.ini; it also runs by itself (an ini copied by hand,
an update without re-patching).

How: the defaults the project ever shipped are kept (config/previous/, plus the current one). The
user's file started from one of them: the one it has the most binding lines in common with. Each
section's binding lines ("Key = ..."; [options] lines too) are compared with that default:

- a key whose lines the user didn't touch takes the new default's lines (new bindings arrive,
  removed ones go);
- a key the user changed, added or emptied keeps the user's lines exactly, in place of the new
  default's;
- sections the user added are kept; a section the new default dropped is kept only if the user
  changed it.

The file is rebuilt from the new default (its comments and order) with those keys put back. The old
file is saved next to it first (truekeys.ini.before-<n>), and nothing is written when the file
already matches the new default.
"""
import argparse, collections, os, re, shutil, sys, tempfile
from contextlib import ExitStack

HEADER = re.compile(r'^\s*\[\s*([^\]:]+?)\s*(?::\s*([^\]]*?)\s*)?\]\s*(?:#.*)?$')


class Section:
    def __init__(self, name, header):
        self.name, self.header, self.lines = name, header, []

    def entries(self):
        """(key, value) of each binding line, in order (value without its comment, spaces collapsed)."""
        return [e for e in (entry(line) for line in self.lines) if e]


def entry(line):
    """(key, value) for a binding line, None for comments and blanks."""
    s = line.strip()
    if not s or s.startswith('#') or s.startswith(';') or '=' not in s:
        return None
    key, value = s.split('=', 1)
    value = value.split('#', 1)[0]
    return key.strip(), ' '.join(value.split())


def parse(text):
    """Sections in file order; lines before the first header go in a section named ''."""
    current = Section('', None)
    sections = {'': current}
    for line in text.splitlines():
        m = HEADER.match(line)
        if m:
            # The game appends bindings in file order. The last header sets the parent.
            name = m.group(1).strip().lower()
            current = sections.setdefault(name, Section(name, line))
            current.header = line
        else:
            current.lines.append(line)
    return list(sections.values())


def parent(section):
    if section and section.header:
        return HEADER.match(section.header).group(2)
    return None


def by_name(sections):
    return {s.name: s for s in sections}


def common(a, b):
    """How many binding lines two parsed files share."""
    sa, sb = by_name(a), by_name(b)
    n = 0
    for name, s in sa.items():
        if name in sb:
            n += sum((collections.Counter(s.entries()) & collections.Counter(sb[name].entries())).values())
    return n


def by_key(section):
    # Repeated options use their last value.
    result = collections.defaultdict(list)
    for key, value in section.entries():
        result[key].append(value)
    return result


# Match native control aliases in data/actions.tsv.
ACTION_IDS = {'3B': 'SPECIAL_ABILITY', '13D': 'MELEE_GRAPPLE', '13E': 'MELEE_GRAPPLE_RELEASE',
              '327': 'MINIGAME_ARCADE_SURVIVOR_SPRINT', '329': 'MINIGAME_ARCADE_SURVIVOR_MEDKIT'}
ORDERED = ('MELEE_GRAPPLE_RELEASE', 'MINIGAME_ARCADE_SURVIVOR_MEDKIT', 'SPECIAL_ABILITY')


def matches(word, action):
    name = re.sub(r'^(?:INPUT_)+', '', word).upper()
    return name == action or (name.startswith('ID_') and ACTION_IDS.get(name[3:].lstrip('0')) == action)


def sources(lines, action):
    """The first native key drives keycaps and hidden focus mappings."""
    for i, line in enumerate(lines):
        e = entry(line)
        if e and any(matches(w, action) for w in e[1].replace(',', ' ').split()):
            yield i, e[0]


def keep_source_order(user, lines, start, action):
    before = [key for _, key in sources(user.lines, action)]
    after = list(sources(lines[start:], action))
    if len(after) == 2 and before == [after[1][1], after[0][1]] and before[0] != before[1]:
        # Keep all earlier lines of a remapped key in order.
        lo, hi = start + after[0][0], start + after[1][0] + 1
        lines[lo:hi] = sorted(lines[lo:hi], key=lambda line: (entry(line) or (None,))[0] != before[0])


def same_bindings(a, b):
    def source_keys(section, action):
        return [key for _, key in sources(section.lines, action)]

    sa, sb = by_name(a), by_name(b)
    names = {s.name for s in a + b if s.entries() or parent(s) is not None}
    return all(n in sa and n in sb and parent(sa[n]) == parent(sb[n])
               and by_key(sa[n]) == by_key(sb[n])
               and (n != 'native' or all(source_keys(sa[n], a) == source_keys(sb[n], a) for a in ORDERED)) for n in names)


def changed_keys(user, base):
    """Keys whose lines differ between the user's section and the base's (added, removed, edited)."""
    u, b = by_key(user), by_key(base)
    return {k for k in u.keys() | b.keys() if u.get(k) != b.get(k)}


def keep_group_order(user, lines, start):
    """A group can only use earlier groups. Keep personal helpers ahead of their callers."""
    order = {}
    for index, (key, _) in enumerate(user.entries()):
        order.setdefault(key.lstrip('@').upper(), index)
    for i in range(start, len(lines)):
        while True:
            item = entry(lines[i])
            if item is None:
                break
            rank = order.get(item[0].lstrip('@').upper(), -1)
            for word in item[1].replace(',', ' ').split():
                group = word.rsplit(':', 1)[-1]
                if not group.startswith('@'):
                    continue
                name = group[1:].upper()
                # Only restore a dependency that was earlier in the user's file.
                if order.get(name, rank) >= rank:
                    continue
                at = next((j for j in range(start, len(lines))
                           if (entry(lines[j]) or ('',))[0].lstrip('@').upper() == name), -1)
                if at > i:
                    lines.insert(i, lines.pop(at))
                    break
            else:
                break


def separate_native(lines, start, user, base, new, defaults, changed):
    """Keep a moved action off its former shared key, even when its other words were edited."""
    def keys(section, action):
        return {k.upper() for _, k in sources(section.lines, action)}

    u = user['native']
    for action, other in [('MELEE_GRAPPLE_RELEASE', 'MELEE_GRAPPLE'),
                          ('MINIGAME_ARCADE_SURVIVOR_MEDKIT', 'MINIGAME_ARCADE_SURVIVOR_SPRINT')]:
        old, new_keys = keys(base, action), keys(new, action)
        if len(old) != 1 or len(new_keys) != 1 or old == new_keys or old.isdisjoint(keys(base, other)):
            continue
        keep = keys(u, action)
        shared = not old.isdisjoint(keep) and not old.isdisjoint(keys(u, other))
        if shared:
            keep -= old
        if shared and not keep:
            keep = new_keys
            dest, = keep

            busy = any(k.upper() == dest for k in changed) or any(
                (s.name in ('common', 'foot', 'aim', 'melee') and k.upper() == dest)
                or (s.name == 'options' and k.endswith('_key') and v.upper() == dest)
                or (any(w.upper().endswith('KEY:' + dest) for w in v.replace(',', ' ').split())
                    and not any(d.name == s.name and (k, v) in d.entries() for d in defaults))
                for s in user.values() for k, v in s.entries()
            )
            if busy:
                # Protect aliases, empty masks, hotkeys and the incoming preset.
                taken = set()
                entries = [e for s in list(user.values()) + defaults for e in s.entries()]
                entries.extend(filter(None, map(entry, lines[start:])))
                for k, v in entries:
                    taken.add(k.upper())
                    taken.update(w.rsplit(':', 1)[-1].upper() for w in v.replace(',', ' ').split())
                keys_to_try = list('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789') + [f'Num{n}' for n in range(10)]
                free = next((k for k in keys_to_try if k.upper() not in taken), None)
                if free:
                    lines.append(f'{free} = {action}   # {dest} is in use')
                else:
                    lines.append(f'# Assign {action} in the editor. {dest} is in use.')
                keep = {free.upper()} if free else set()
        native = lines[start:]
        del lines[start:]
        for line in native:
            e = entry(line)
            if e and e[0].upper() not in keep:
                words = e[1].replace(',', ' ').split()
                rest = [w for w in words if not matches(w, action)]
                if len(rest) != len(words):
                    if rest:
                        comment = '  #' + line.split('#', 1)[1] if '#' in line else ''
                        lines.append(f"{e[0]} = {' '.join(rest)}{comment}")
                    continue
            lines.append(line)


# Holdable keys from crates/controls/src/key_codes.rs. Wheel notches are transient
# and F13-F24 are internal slots.
HOLD_KEYS = set('''mouse1 mouse2 mouse3 mouse4 mouse5 backspace tab enter pause capslock esc space
pageup pagedown end home left up right down insert delete num0 num1 num2 num3 num4 num5 num6 num7
num8 num9 nummul numadd numsub numdecimal numdiv lshift rshift lctrl rctrl lalt ralt semicolon
equals comma minus period slash grave lbracket backslash rbracket quote'''.split())


def hold_key(name):
    if not name.isascii():
        return None
    key = name.lower()
    if key == 'escape':
        return 'esc'
    if key in HOLD_KEYS or (len(key) == 1 and key.isalnum()):
        return key
    m = re.fullmatch(r'f\+?0*([1-9]|1[0-2])', key)
    return 'f' + m[1] if m else None


def foot_radio_hold(value):
    """A direct hold, without another layer or group that could mask it."""
    def layer(w):
        return w.startswith('layer:') and w[6:].lower() == 'radio'

    words = value.replace(',', ' ').split()
    return (any(map(layer, words))
            and not any('@' in w or ('layer:' in w and not layer(w)) for w in words)
            and any(re.fullmatch(r'(?:hold:)?key:[fF]\+?0*15', w) for w in words))


def keep_foot_radio(out, foot, radio, user, changed):
    def personal(key, value):
        return key in changed and foot_radio_hold(value)

    def physical(line):
        e = entry(line)
        return hold_key(e[0]) if e else None

    keys = {hold_key(k) for k, v in user.entries() if personal(k, v)}
    moved = False
    for code in keys - {None}:
        before = [line for line in user.lines if physical(line) == code]
        slots = [i for i in foot if physical(out[i]) == code]
        if not slots:
            continue
        # Grouping by spelling can change the last line for a physical key.
        # Restore the user's order only if all the same lines survived.
        if len(before) > 1 and sorted(before) == sorted(out[i] for i in slots):
            for i, line in zip(slots, before):
                out[i] = line
        if before[-1] == out[slots[-1]] and personal(*entry(before[-1])):
            if not any(physical(out[i]) == code for i in radio):
                moved = True
    # Skip only a newly added default, never a user's own row.
    if moved:
        for i in foot:
            e = entry(out[i])
            if e and e[1] == 'key:F15 layer:radio' and not user_lines(user, e[0]):
                del out[i]
                break


def merge(user_text, base_text, new_text):
    """The new default with the user's changes (relative to `base`) put back; and a list of them."""
    user, base, new = parse(user_text), parse(base_text), parse(new_text)
    su, sb = by_name(user), by_name(base)
    kept = []
    out = []
    foot = radio = None
    for sec in new:
        u, b = su.get(sec.name), sb.get(sec.name)
        source = u if u and parent(u) != parent(b) else sec
        if source.header is not None:
            out.append(source.header)
        keys = set()
        if u is not None:
            keys = changed_keys(u, b if b is not None else Section(sec.name, None))
        placed = set()
        start = len(out)
        lines = list(sec.lines)
        # Trailing blank lines stay at the section's end, after anything appended.
        tail = []
        while lines and not lines[-1].strip():
            tail.insert(0, lines.pop())
        for line in lines:
            e = entry(line)
            if e and e[0] in keys:
                if e[0] not in placed:
                    placed.add(e[0])
                    out.extend(user_lines(u, e[0]))
                continue
            out.append(line)
        for key in sorted(keys - placed, key=lambda k: first_index(u, k)):
            got = user_lines(u, key)
            out.extend(got)
            placed.add(key)
        if sec.name == 'foot' and keys:
            foot = range(start, len(out)), u, keys
        if sec.name == 'radio':
            radio = range(start, len(out))
        if sec.name == 'groups' and keys:
            keep_group_order(u, out, start)
        if sec.name == 'native' and u is not None and b is not None:
            separate_native(out, start, su, b, sec, new, keys)
        out.extend(tail)
        if sec.name == 'native' and u is not None:
            for action in ORDERED:
                keep_source_order(u, out, start, action)
        if keys:
            kept.append((sec.name or '(top)', sorted(keys)))
    if foot and radio is not None:
        rows, u, keys = foot
        keep_foot_radio(out, rows, radio, u, keys)
    # Sections only the user has (or the new default dropped but the user changed).
    new_names = {s.name for s in new}
    for sec in user:
        if sec.name in new_names or sec.header is None:
            continue
        b = sb.get(sec.name)
        if b is not None and parent(sec) == parent(b) and not changed_keys(sec, b):
            continue
        out.append('')
        out.append(sec.header)
        out.extend(sec.lines)
        kept.append((sec.name, ['(whole section)']))
    text = '\n'.join(out)
    if new_text.endswith('\n') and not text.endswith('\n'):
        text += '\n'
    return text, kept


def user_lines(section, key):
    return [line for line in section.lines if (entry(line) or (None,))[0] == key]


def first_index(section, key):
    for i, line in enumerate(section.lines):
        if (entry(line) or (None,))[0] == key:
            return i
    return 1 << 30


def read(path):
    with open(path, encoding='utf-8') as f:
        return f.read()


def load_defaults(previous_dir, new_text):
    """Every shipped default (earlier ones, then the new one), as (name, text)."""
    out = []
    if previous_dir and os.path.isdir(previous_dir):
        for name in sorted(os.listdir(previous_dir)):
            if name.endswith('.ini'):
                out.append((name, read(os.path.join(previous_dir, name))))
    out.append(('current', new_text))
    return out


def write_upgrade(ini_path, merged):
    """Keep the live ini in place until both the new file and its backup are complete."""
    with ExitStack() as cleanup:
        tmp = tempfile.NamedTemporaryFile(dir=os.path.dirname(os.path.abspath(ini_path)), delete=False)
        cleanup.callback(os.unlink, tmp.name)
        with tmp:
            tmp.write(merged.encode('utf-8'))

        # Reserve the first free backup without overwriting an existing file or link.
        n = 1
        while True:
            backup = f'{ini_path}.before-{n}'
            try:
                saved = open(backup, 'xb', opener=lambda path, flags: os.open(path, flags, 0o600))
                break
            except (FileExistsError, PermissionError):
                # Windows can deny access if a directory already occupies this name.
                if not os.path.lexists(backup):
                    raise
                n += 1
        cleanup.callback(os.unlink, backup)
        with saved, open(ini_path, 'rb') as original:
            shutil.copyfileobj(original, saved)

        os.replace(tmp.name, ini_path)
        cleanup.pop_all()
        return backup


def upgrade(ini_path, new_text, previous_dir, dry_run=False, say=print):
    """Upgrades `ini_path` in place. Returns what happened, for the caller's message."""
    user_text = read(ini_path)
    user = parse(user_text)
    new = parse(new_text)
    if same_bindings(user, new):
        say(f'{ini_path}: up to date')
        return 'current'
    defaults = load_defaults(previous_dir, new_text)
    name, base_text = max(defaults, key=lambda d: common(user, parse(d[1])))
    merged, kept = merge(user_text, base_text, new_text)
    # A previous default can differ from the current one only in its comments.
    current = name == 'current' or same_bindings(parse(base_text), new)
    if merged == user_text or (current and same_bindings(parse(merged), user)):
        say(f'{ini_path}: your changes are all there is to keep; nothing to add')
        return 'current'
    say(f'{ini_path}: started from default {name}; '
        + (f'keeping your changes to {sum(len(k) for _, k in kept)} key(s):' if kept else 'no changes of yours to keep'))
    for section, keys in kept:
        say(f'  [{section}] ' + ' '.join(keys))
    if dry_run:
        return 'dry-run'
    backup = write_upgrade(ini_path, merged)
    say(f'{ini_path}: upgraded to the new default (the old file is {os.path.basename(backup)})')
    return 'upgraded'


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    root = os.path.dirname(here)
    find = lambda *c: next((os.path.join(root, *p) for p in c if os.path.exists(os.path.join(root, *p))), os.path.join(root, *c[0]))
    ap = argparse.ArgumentParser(description='Upgrades a truekeys.ini to the new default, keeping your changes.')
    ap.add_argument('ini', help='your truekeys.ini (next to the game)')
    ap.add_argument('--default', default=find(('config', 'truekeys.ini'), ('truekeys.ini',)))
    ap.add_argument('--previous', default=find(('config', 'previous'), ('previous',)))
    ap.add_argument('--dry-run', action='store_true', help='only say what would change')
    a = ap.parse_args()
    if os.path.abspath(a.ini) == os.path.abspath(a.default):
        sys.exit('that is the default file itself; give the one next to the game')
    upgrade(a.ini, read(a.default), a.previous, a.dry_run)


if __name__ == '__main__':
    main()
