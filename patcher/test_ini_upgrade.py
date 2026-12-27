"""Tests for ini_upgrade.py against the real defaults (python3 -m unittest discover patcher)."""
import os, shutil, tempfile, unittest
from pathlib import Path
from unittest.mock import patch

import ini_upgrade as up

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PREVIOUS = os.path.join(ROOT, 'config', 'previous')
NEW = up.read(os.path.join(ROOT, 'config', 'truekeys.ini'))
FIRST = up.read(os.path.join(PREVIOUS, sorted(os.listdir(PREVIOUS))[0]))


def bindings(text, section):
    return up.by_name(up.parse(text))[section].entries()


class Upgrade(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()
        self.ini = os.path.join(self.dir, 'truekeys.ini')

    def tearDown(self):
        shutil.rmtree(self.dir)

    def run_upgrade(self, text):
        with open(self.ini, 'w', encoding='utf-8') as f:
            f.write(text)
        said = []
        result = up.upgrade(self.ini, NEW, PREVIOUS, say=said.append)
        return result, up.read(self.ini), said

    def test_auto_camera_is_a_personal_setting(self):
        user = NEW.replace('vehicle_auto_center = off', 'vehicle_auto_center = auto  # mine')
        self.assertIn('vehicle_auto_center = auto', user)
        result, text, _ = self.run_upgrade(user)
        self.assertEqual(result, 'current')
        self.assertEqual(text, user)
        self.assertFalse(os.path.exists(self.ini + '.before-1'))

    def test_untouched_old_default_becomes_the_new_one(self):
        result, text, _ = self.run_upgrade(FIRST)
        self.assertEqual(result, 'upgraded')
        self.assertEqual(text, NEW)
        self.assertTrue(os.path.exists(self.ini + '.before-1'))

    def test_upgrade_skips_existing_files_and_keeps_the_exact_old_bytes(self):
        old = FIRST.replace('\n', '\r\n').encode('utf-8')
        Path(self.ini).write_bytes(old)
        tmp, previous = Path(self.ini + '.tmp'), Path(self.ini + '.before-1')
        tmp.write_bytes(b'other save')
        previous.write_bytes(b'older backup')
        Path(self.ini + '.before-2').mkdir()
        self.assertEqual(up.upgrade(self.ini, NEW, PREVIOUS, say=lambda _: None), 'upgraded')
        self.assertEqual(up.read(self.ini), NEW)
        self.assertTrue(Path(self.ini + '.before-2').is_dir())
        self.assertEqual(Path(self.ini + '.before-3').read_bytes(), old)
        self.assertEqual(previous.read_bytes(), b'older backup')
        self.assertEqual(tmp.read_bytes(), b'other save')

    def test_partial_backup_is_removed_without_touching_the_ini(self):
        old = FIRST.encode('utf-8')
        Path(self.ini).write_bytes(old)

        def interrupted(src, dst):
            dst.write(src.read(10))
            raise OSError('disk full')

        with patch('shutil.copyfileobj', interrupted), self.assertRaises(OSError):
            up.upgrade(self.ini, NEW, PREVIOUS, say=lambda _: None)
        self.assertEqual(Path(self.ini).read_bytes(), old)
        self.assertEqual(os.listdir(self.dir), ['truekeys.ini'])

    def test_failed_commit_keeps_the_ini_in_place(self):
        old = FIRST.encode('utf-8')
        Path(self.ini).write_bytes(old)
        replace = os.replace

        def refuse_install(src, dst):
            if dst == self.ini:
                raise PermissionError('locked')
            replace(src, dst)

        with patch('os.replace', refuse_install), self.assertRaises(PermissionError):
            up.upgrade(self.ini, NEW, PREVIOUS, say=lambda _: None)
        self.assertEqual(Path(self.ini).read_bytes(), old)
        self.assertEqual(os.listdir(self.dir), ['truekeys.ini'])

    def test_keep_personal_groups_before_the_stock_groups_that_use_them(self):
        old = '[groups]\n@LS_UP = MOVE_UD*-1\n[foot]\nW = @LS_UP\n'
        new = old + '[options]\nlog = off\n'
        user = ('[groups]\n@UP = MOVE_UP_ONLY  # my layout\n@FORWARD = @up\n'
                '[groups]\n@LS_UP = @FORWARD,MOVE_UD*-1\n[foot]\nZ = @LS_UP\n')
        text, _ = up.merge(user, old, new)
        self.assertIn('@UP = MOVE_UP_ONLY  # my layout\n@FORWARD = @up\n@LS_UP = @FORWARD,MOVE_UD*-1\n', text)
        self.assertIn('Z = @LS_UP\n', text)
        cycle = '[groups]\n@LS_UP = @OTHER\n@OTHER = @LS_UP\n'
        self.assertTrue(up.merge(cycle, old, new)[0].startswith(cycle))

    def test_users_changes_stay_and_new_bindings_arrive(self):
        old = FIRST.replace('tap_ms = 120', 'tap_ms = 90', 1)
        old = old.replace('\n[foot]\n', '\n[foot]\nF5 = JUMP   # mine\n', 1)
        result, text, said = self.run_upgrade(old)
        self.assertEqual(result, 'upgraded')
        self.assertIn(('tap_ms', '90'), bindings(text, 'options'))
        self.assertNotIn(('tap_ms', '120'), bindings(text, 'options'))
        self.assertIn('F5 = JUMP   # mine', text)
        self.assertIn(('Q', 'toggle:key:F15 toggle:layer:radio'), bindings(text, 'vehicle'))
        self.assertIn('[radio : -]', text)
        self.assertTrue(any('tap_ms' in s for s in said), said)

    def test_a_key_the_user_removed_stays_removed(self):
        lines = [l for l in FIRST.splitlines(keepends=True) if not l.startswith('Mouse3 = key:C')]
        self.assertNotEqual(len(lines), len(FIRST.splitlines(keepends=True)))
        _, text, _ = self.run_upgrade(''.join(lines))
        self.assertNotIn('Mouse3', [k for k, _ in bindings(text, 'foot')])

    def test_custom_file_not_rewritten_on_comment_only_default_tie(self):
        previous = os.path.join(self.dir, 'prior')
        os.mkdir(previous)
        with open(os.path.join(previous, 'old.ini'), 'w', encoding='utf-8') as f:
            f.write('# earlier\n[foot]\nF5 = JUMP\n')
        new = '# current\n[foot]\nF5 = JUMP\n'
        user = '# mine\n[foot]\nF5 = JUMP\nF6 = COVER\n'
        with open(self.ini, 'w', encoding='utf-8') as f:
            f.write(user)
        result = up.upgrade(self.ini, new, previous, say=lambda _: None)
        self.assertEqual(result, 'current')
        self.assertEqual(up.read(self.ini), user)
        self.assertFalse(os.path.exists(self.ini + '.before-1'))

    def test_repeated_sections_keep_keys_from_both_blocks(self):
        first_block = FIRST.replace('\n[foot]\n', '\n[foot]\nF5 = LOOK_BEHIND   # mine\n', 1)
        user = first_block + '\n[foot : -]\nF6 = JUMP  # added later\n[native]\nF7 = COVER\n[options]\nvodka = on\n'
        result, text, _ = self.run_upgrade(user)
        self.assertEqual(result, 'upgraded')
        self.assertEqual(up.read(self.ini + '.before-1'), user)
        for line in ['F5 = LOOK_BEHIND   # mine', 'F6 = JUMP  # added later', 'F7 = COVER', 'vodka = on']:
            self.assertEqual(text.splitlines().count(line), 1, line)
        self.assertIn('[foot : -]', text)
        self.assertIn('[radio : -]', text)
        result, text2, _ = self.run_upgrade(text)
        self.assertEqual((result, text2), ('current', text))

    def test_repeated_keys_keep_their_order_across_sections(self):
        user = '[menu]\nEnter = FRONTEND_ACCEPT\n[mouse]\nsensitivity = 1\n[menu]\nEnter = MAP_MENU_ACCEPT\n'
        base = '[menu]\nEnter = FRONTEND_ACCEPT\n'
        new = '[menu]\nEnter = GAME_MENU_ACCEPT\n[mouse]\nsensitivity = 1\n'
        merged, _ = up.merge(user, base, new)
        self.assertIn('Enter = FRONTEND_ACCEPT\nEnter = MAP_MENU_ACCEPT\n', merged)
        self.assertNotIn('Enter = GAME_MENU_ACCEPT', merged)
        self.assertFalse(up.same_bindings(up.parse(user), up.parse(base + '[mouse]\nsensitivity = 1\n')))

    def test_native_split_preserves_remaps_deletions_and_unrelated_words(self):
        for action, other in [('MELEE_GRAPPLE_RELEASE', 'MELEE_GRAPPLE'),
                              ('MINIGAME_ARCADE_SURVIVOR_MEDKIT', 'MINIGAME_ARCADE_SURVIVOR_SPRINT')]:
            old = f'[native]\nR = {other} {action}\n'
            new = f'[native]\nR = {other}\nJ = {action}\n'
            for source, expected in [
                (old + '[native]\nR = SHOVE\n', ['J']),
                (old + f'[native]\nR = SHOVE\nF7 = {action}\n', ['F7']),
                (old + '[native]\nJ = THROW_CANCEL\n', ['A']),
                (old + '[foot]\nJ = key:G\n', ['A']),
                (old + '[options]\npressure_key = J\n', ['A']),
                (old + '[photo : -]\nJ = LOOK_LR*-0.65\n', ['J']),
                (old + '[foot]\nJ = key:A\nb =\n[options]\naim_look_key = C\n', ['D']),
                (f'[native]\nR = {other}\n', []),
                (f'[native]\nR = {other}\nF6 = {action}\n', ['F6']),
            ]:
                out, _ = up.merge(source, old, new)
                self.assertEqual([k for k, v in bindings(out, 'native') if action in v.split()], expected, out)
                self.assertIn(source.splitlines()[-1], out)

    def test_an_unchanged_pair_keeps_its_source_order_across_native_sections(self):
        old = '[native]\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n'
        new = old + 'J = MELEE_GRAPPLE_RELEASE\n'
        custom = '[native]\nF6 = INPUT_ID_329\n'
        for user in (custom + old, old + custom):
            text, _ = up.merge(user, old, new)
            self.assertEqual(text.index('F6 =') < text.index('LShift ='), user.startswith(custom))
            self.assertEqual(up.merge(text, old, new)[0], text)

    def test_split_actions_honor_numeric_names_and_comma_separated_targets(self):
        old = '[native]\nR = MELEE_GRAPPLE MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n'
        new = '[native]\nR = MELEE_GRAPPLE\nJ = MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n'
        user = '[native]\nR = RELOAD,ID_13d,INPUT_ID_0013E # mine\nLShift = ID_327,ID_329\n[foot]\nX = tap:key:J,key:A\n'
        text, _ = up.merge(user, old, new)
        self.assertIn('R = RELOAD ID_13d  # mine\n', text)
        self.assertIn('B = MELEE_GRAPPLE_RELEASE', text)
        self.assertIn('LShift = ID_327\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n', text)
        self.assertIn('X = tap:key:J,key:A\n', text)
        self.assertEqual(up.merge(text, old, new)[0], text)
        custom = old + '[native]\nF7 = ID_013E\n'
        text, _ = up.merge(custom, old, new)
        self.assertIn('F7 = ID_013E\n', text)
        self.assertNotIn('MELEE_GRAPPLE_RELEASE', text)

    def test_two_conflicting_destinations_choose_distinct_unused_keys(self):
        old = '[native]\nR = MELEE_GRAPPLE MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT MINIGAME_ARCADE_SURVIVOR_MEDKIT\n'
        new = '[native]\nR = MELEE_GRAPPLE\nJ = MELEE_GRAPPLE_RELEASE\nLShift = MINIGAME_ARCADE_SURVIVOR_SPRINT\nC = MINIGAME_ARCADE_SURVIVOR_MEDKIT\n[map : -]\nA = key:B\n'
        user = old + 'J = SHOVE\nC = THROW_CANCEL\n'
        out, _ = up.merge(user, old, new)
        self.assertIn('J = SHOVE\n', out)
        self.assertIn('C = THROW_CANCEL\n', out)
        self.assertIn('D = MELEE_GRAPPLE_RELEASE', out)
        self.assertIn('E = MINIGAME_ARCADE_SURVIVOR_MEDKIT', out)

    def test_repeated_options_keep_the_effective_last_value(self):
        old = '[options]\nvodka = off\n[options]\nvodka = on\n'
        user = '[options]\nvodka = on\n[options]\nvodka = off\n'
        new = '[options]\nvodka = on\noverlay_key =\n'
        self.assertFalse(up.same_bindings(up.parse(old), up.parse(user)))
        text, _ = up.merge(user, old, new)
        self.assertEqual(text, '[options]\nvodka = on\nvodka = off\noverlay_key =\n')

    def test_focus_remaps_keep_the_physical_key_ahead_of_the_helper(self):
        old = '[native]\nCapsLock = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY\n[common]\nCapsLock = key:F14\n'
        new = old + '[options]\nlog = off\n'
        for key in ('Mouse4', 'Mouse5', 'J'):
            rows = f'{key} = SHOVE\n{key} = INPUT_SPECIAL_ABILITY  # mine\n'
            user = f'[native]\n{rows}[native]\nF14 = SPECIAL_ABILITY\n[common]\n{key} = key:F14\n'
            text, _ = up.merge(user, old, new)
            self.assertIn(rows + 'F14 = SPECIAL_ABILITY\n', text)
            self.assertIn(f'{key} = key:F14\n', text)
            self.assertEqual(up.merge(text, old, new)[0], text)
        removed = old.replace('F14 = SPECIAL_ABILITY\n', '')
        self.assertNotIn('F14 = SPECIAL_ABILITY', up.merge(removed, old, new)[0])
        reversed_pair = old.replace('CapsLock = SPECIAL_ABILITY\nF14 = SPECIAL_ABILITY',
                                    'F14 = SPECIAL_ABILITY\nCapsLock = SPECIAL_ABILITY')
        self.assertFalse(up.same_bindings(up.parse(reversed_pair), up.parse(old)))
        self.assertTrue(up.merge(reversed_pair, old, new)[0].startswith(reversed_pair))

    def test_inheritance_matters_on_empty_sections(self):
        old = '[car : vehicle]\n'
        user = '[car : -]\n'
        self.assertFalse(up.same_bindings(up.parse(old), up.parse(user)))
        text, _ = up.merge(user, old, '[bike]\n')
        self.assertIn('[car : -]', text)

    def test_upgrade_keeps_a_moved_foot_radio_without_adding_another_opener(self):
        for name in ('030-bb083e8.ini', '031-fb73083.ini'):
            old = up.read(os.path.join(PREVIOUS, name)).replace('Left = key:F15 layer:radio\n', '')
            own = 'K = JUMP layer:Radio,key:f15  # mine\n'
            user = old.replace('[foot]\n', '[foot]\n' + own, 1)
            result, text, _ = self.run_upgrade(user)
            self.assertEqual(result, 'upgraded')
            self.assertIn(own, text)
            self.assertNotIn('Left', [k for k, _ in bindings(text, 'foot')])
            self.assertIn(('Q', 'toggle:key:F15 toggle:layer:radio'), bindings(text, 'vehicle'))
            self.assertEqual(self.run_upgrade(text)[:2], ('current', text))

    def test_only_an_effective_personal_hold_replaces_an_incoming_foot_radio(self):
        base = '[foot]\n'
        default = 'Left = key:F15 layer:radio\n'
        new = base + default + '[radio : -]\nR = JUMP\n'

        def update(rows):
            return up.merge(base + rows + '\n', base, new)[0]

        for other in (
            'K = key:F15', 'K = layer:radio', 'K = toggle:key:F15 toggle:layer:radio',
            'K = ON_FOOT_NEXT_RADIO ON_FOOT_RADIO_ON_OFF', 'K = tap:key:F15 layer:radio',
            'F16 = key:F15 layer:radio', 'Unknown = key:F15 layer:radio', 'R = key:F15 layer:radio',
            'K = key:F15 layer:radio\n[radio : -]\nk =', 'K = key:F15 layer:radio\n[foot]\nk =',
            'F1 = key:F15 layer:radio\nF001 =',
            'K = key:F15 layer:radio layer:other\n[other : -]\nK = JUMP',
            'K = key:F15 layer:radio @more\n[groups]\n@more = layer:other\n[other : -]\nK = JUMP',
        ):
            self.assertIn(default, update(other), other)
        for rows in ('K = JUMP\nk =\nK = key:F15 layer:radio', 'Mouse4 = hold:key:F15 layer:radio',
                     'K = key:F015 layer:radio', 'K = key:F15 layer:radio\nJ = key:F15 layer:radio'):
            text = update(rows)
            self.assertIn(rows, text)
            self.assertNotIn(default, text)
        disabled = 'K = JUMP\nk = key:F15 layer:radio\nK ='
        text = update(disabled)
        self.assertIn(disabled, text)
        self.assertIn(default, text)
        for explicit in ('Left =', 'Left = JUMP', 'Left = key:F15 layer:radio'):
            rows = explicit + '\nK = key:F15 layer:radio'
            self.assertIn(rows, update(rows))

    def test_current_file_is_left_alone(self):
        result, text, _ = self.run_upgrade(NEW)
        self.assertEqual(result, 'current')
        self.assertEqual(text, NEW)
        self.assertFalse(os.path.exists(self.ini + '.before-1'))

    def test_a_section_of_the_users_own_is_kept(self):
        _, text, _ = self.run_upgrade(FIRST + '\n[mine : -]\nK = JUMP\n')
        self.assertIn('[mine : -]', text)
        self.assertIn(('K', 'JUMP'), bindings(text, 'mine'))


if __name__ == '__main__':
    unittest.main()
