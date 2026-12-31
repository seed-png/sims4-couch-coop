"""Couch co-op, the part inside The Sims 4's own Python: tells the picture part where both Sims are and does what the players choose."""
import mmap, struct, sys, time, traceback, os, re, math, json
MEMORY = os.path.join(os.environ['USERPROFILE'], 'SimsCouch', 'players.json')
import clock, services
SIZE = 1 << 17
MENU, ASK, ROOM = 4096, 65536, 16384     # texts to the screen, orders from the controllers, room for each player

PAGE = 'github.com/seed-png/sims4-couch-coop'

class Words:
    """the game's own texts"""
    def __init__(self):
        self.b, self.n = b'', 0
        self.load()
    def load(self):
        try:
            with open(os.path.join(os.environ['USERPROFILE'], 'SimsCouch', 'words.bin'), 'rb') as f: self.b = f.read()
            self.n = struct.unpack_from('<I', self.b)[0]
        except OSError: pass
    def get(self, key):
        a, b = 0, self.n
        while a < b:
            m = (a + b) // 2
            k, at = struct.unpack_from('<II', self.b, 4 + m * 8)
            if k == key:
                at += 4 + self.n * 8
                return self.b[at:self.b.index(b'\0', at)].decode('utf8', 'replace')
            if k < key: a = m + 1
            else: b = m
        return ''
    PRONOUN = {'subjective': ('he', 'she'), 'objective': ('him', 'her'), 'possessivedependent': ('his', 'her'), 'possessiveindependent': ('his', 'hers'), 'reflexive': ('himself', 'herself')}
    def say(self, s, deep=0):
        if s is None or deep > 5: return ''
        t, tok = self.get(s.hash), s.tokens
        def one(m):
            g, i, what = m.group(1), int(m.group(2)), m.group(3)
            if i >= len(tok): return ''
            k = tok[i]
            if g: return what if (g == 'F') == bool(k.is_female) else ''
            w = what.lower()
            if k.type == 1:
                if 'pronoun' in w:
                    for n, v in self.PRONOUN.items():
                        if n in w: return v[bool(k.is_female)]
                if 'last' in w: return k.last_name
                if 'full' in w or w == 'simname': return ('%s %s' % (k.first_name, k.last_name)).strip()
                return k.first_name
            if k.type == 2: return self.say(k.text_string, deep + 1)
            if k.type == 3: return k.raw_text
            if k.type == 4: return ('\u00a7' if 'money' in w else '') + format(int(k.number) if k.number == int(k.number) else round(k.number, 1), ',')
            if k.type == 5: return k.custom_name or self.get(k.custom_description if 0 else k.catalog_name_key)
            return ''
        t = re.sub(r'\{([MF]?)(\d+)\.([^{}]*)\}', one, t)
        # one or many: {S0.Egg}{P0.Eggs}
        def many(m):
            i = int(m.group(2) or 0)
            one_ = i < len(tok) and tok[i].type == 4 and tok[i].number == 1
            return m.group(3) if (m.group(1) == 'S') == (one_ or i >= len(tok) or tok[i].type != 4) else ''
        t = re.sub(r'\{([SP])(\d*)\.([^{}]*)\}', many, t)
        return re.sub(r'<[^>]*>', '', t).replace('\\n', ' ').replace('\n', ' ').replace('\t', ' ').strip()

class Couch:
    def __init__(self):
        path = os.path.join(os.environ['USERPROFILE'], 'SimsCouch', 'page.bin')
        with open(path, 'ab') as f:
            if f.tell() < SIZE: f.write(bytes(SIZE - f.tell()))
        with open(path, 'r+b') as f: self.m = mmap.mmap(f.fileno(), SIZE)
        self.sims = [0, 0]            # who each player has now
        self.house, self.kept = 0, [0, 0]
        self.said = False
        self.goal = [None, None]
        self.club = [0, 0]            # the social group each player looks at
        self.busy = False              # a second player is there
        self.tracks = ['', '']         # the story's goals, always in sight
        self.zone = 0
        self.look = None
        self.arrived = None
        self.later = {}               # what Sims who are away shall do once back
        self.own = [0, 0]             # who they chose
        self.guess = 0                # player 2's Sim when nobody was here to choose
        self.seen = [0, 0]
        self.sent = [None, None]
        self.words = Words()
        self.menu = [None, None]      # what is open: a Menu
        self.hover = ['', '']
        self.state = ['', '']
        self.note = [('', 0), ('', 0)]
        self.asks = [None, None]
        self.aim = [None, None]       # the thing under each pointer
        self.jump = ['', '']
        self.big = None               # a window only the game itself can show: its number and the player it is about
        self.lent = None              # the game's own screen belongs to one player: who, and the speed before
        self.held = None              # the menu in the middle stops the clock: whose it is, and the speed before
        self.view = [None, None]      # the floor a player chose to look at; None = that of the Sim
        self.stood = [None, None]     # the floor their Sim was on
        self.lift = ['', '']
        self.n = 0
        self.errors = 0
        self.seen = [struct.unpack_from('<I', self.m, ASK + p * ROOM)[0] for p in (0, 1)]
        for p in (0, 1): struct.pack_into('<I', self.m, 8 + p * 4, self.seen[p])     # old orders count as read

    # --- who plays whom
    def household(self):
        h = services.active_household()
        return [s for s in h.instanced_sims_gen() if s.is_selectable] if h else []
    def sim(self, p):
        for s in self.household():
            if s.sim_id == self.sims[p]: return s
    def memory(self):
        try:
            with open(MEMORY) as f: return json.load(f)
        except Exception: return {}
    def choose(self):
        z = services.current_zone_id()
        if z != self.zone:
            self.zone, self.menu, self.aim, self.asks, self.big = z, [None, None], [None, None], [None, None], None
            self.held, self.view = None, [None, None]
            # they travelled from the map one of them had opened: what was put aside for that is put back here
            self.arrived, self.lent = (self.n, self.lent[1]) if self.lent else None, None
        have = self.household()
        ids = [s.sim_id for s in have]
        was = self.sims[0]
        if not ids: return
        c = services.client_manager().get_first_client()
        h = services.active_household()
        if self.house != h.id:
            # who played whom here the last time
            self.house = h.id
            family = [i.sim_id for i in h.sim_info_gen()]
            self.own = [i if i in family else 0 for i in self.memory().get(str(h.id), [0, 0])]
            self.kept = list(self.own)
        if not self.own[0]:
            self.own[0] = c.active_sim.sim_id if c and c.active_sim in have else ids[0]
        if not self.own[1] or self.own[1] in (self.own[0], self.guess):
            # somebody who is here; else somebody of the family who is out, until one is here or the player changes
            here = next((i for i in ids if i != self.own[0]), 0)
            away = next((i.sim_id for i in h.sim_info_gen() if i.sim_id != self.own[0] and not i.is_baby), 0)
            self.own[1] = here or away
            self.guess = 0 if here else away
        if self.own != self.kept:
            self.kept = list(self.own)
            m = self.memory(); m[str(h.id)] = self.own
            with open(MEMORY, 'w') as f: json.dump(m, f)
        # Each keeps their own Sim, also while it is away. Two players never share one; switching is up to them.
        for p in (0, 1):
            now = self.own[p] if self.own[p] in ids else 0
            if now != self.sims[p]: self.sims[p], self.menu[p], self.aim[p], self.hover[p] = now, None, None, ''
        if self.sims[0] != was and self.sims[0] and c: c.set_active_sim_by_id(self.sims[0])
        if self.arrived and self.sims[0] and c and services.current_zone().is_zone_running:
            if c.active_sim is None or c.active_sim.sim_id != self.sims[0]: c.set_active_sim_by_id(self.sims[0])
            if self.n - self.arrived[0] > 20:
                from clock import ClockSpeedMode as S, GameSpeedChangeSource as W
                # (the trip itself stops the clock, sometimes before that was noted: whoever arrives finds it running, as in the game)
                services.game_clock_service().set_clock_speed(S.NORMAL if self.arrived[1] == S.PAUSED else self.arrived[1], source=W.GAMEPLAY)
                self.arrived = None

    # --- the shared page
    def middle(self):
        """the middle of the lot while it can be looked at (not while travelling)"""
        z = services.current_zone()
        if z is None or not z.is_zone_running or z.is_zone_shutting_down or not self.own[0]: return None
        try: return services.active_lot().position
        except Exception: return None
    def where(self):
        for p in (0, 1):
            s = self.sim(p)
            if s is None:
                self.view[p], self.stood[p], self.lift[p] = None, None, ''
                # 2: the Sim is out, but the place is there to look at
                at = self.middle()
                struct.pack_into('<4fiI', self.m, 16 + p * 32, *((at.x, at.y, at.z, 0, 0, 2) if at else (0, 0, 0, 0, 0, 0)))
                continue
            t, f = s.position, s.forward
            if s.level != self.stood[p] or s.level == self.view[p]: self.stood[p], self.view[p], self.lift[p] = s.level, None, ''
            struct.pack_into('<4fiI', self.m, 16 + p * 32, t.x, t.y, t.z, math.atan2(f.x, f.z), self.level(p, s), 1)
            h = self.head(s)
            struct.pack_into('<3f', self.m, 128 + p * 16, h[0], h[1], h[2])
        self.n += 1
        struct.pack_into('<I', self.m, 0, self.n)
    # how high the head is compared with standing; the script only knows the joints of a standing Sim
    LOW = (('sit', 0.64), ('kneel', 0.64), ('bath', 0.45), ('tub', 0.6), ('sleep', 0.45), ('bed', 0.45), ('lie', 0.4), ('nap', 0.45), ('relax', 0.45))
    def head(self, s):
        """the top of the Sim's head, also when sitting or lying"""
        t = s.position
        try: name = str(s.posture).lower()
        except Exception: name = ''
        low = next((v for k, v in self.LOW if name.startswith(k)), 1.0)
        # lying on the grass counts as standing for the game; there the deed tells it
        try:
            if low == 1.0 and any(k in type(i).__name__.lower() for i in s.si_state for k in ('stargaz', 'cloudgaz', 'moonbath', 'sunbath')): low = 0.4
        except Exception: pass
        try:
            import sims4.hash_util
            j = s.get_joint_transform_for_joint(sims4.hash_util.hash32('b__Head__')).translation
            if abs(j.x - t.x) < 2 and abs(j.z - t.z) < 2 and 0.1 < j.y - t.y < 2.5: return (j.x, t.y + (j.y - t.y) * low + 0.22, j.z)
        except Exception: pass
        return (t.x, t.y + (1.0 if getattr(s.sim_info, 'is_child', False) else 1.75) * low, t.z)
    def show(self, p, text):
        """text for player p's half of the screen"""
        if text == self.sent[p]: return
        self.sent[p] = text
        b = text.encode('utf8')[:ROOM - 16]
        at = MENU + p * ROOM
        n = struct.unpack_from('<I', self.m, at)[0]
        struct.pack_into('<I', self.m, at, n + 1 | 1)          # odd = being written
        self.m[at + 8:at + 8 + len(b)] = b
        struct.pack_into('<I', self.m, at + 4, len(b))
        struct.pack_into('<I', self.m, at, (n + 1 | 1) + 1)
    def asked(self, p):
        """the orders since last time: one a line"""
        at = ASK + p * ROOM
        n, l = struct.unpack_from('<II', self.m, at)
        if n == self.seen[p] or n & 1: return []
        t = bytes(self.m[at + 8:at + 8 + l]).decode('utf8', 'replace')
        if struct.unpack_from('<I', self.m, at)[0] != n: return []
        self.seen[p] = n
        struct.pack_into('<I', self.m, 8 + p * 4, n)            # read
        return t.split('\n')

    # --- floors
    def level(self, p, sim):
        """the floor a player looks at"""
        return sim.level if self.view[p] is None else self.view[p]
    def height(self, sim, level):
        """how high that floor lies where the Sim is"""
        y = sim.position.y
        if level == sim.level: return y
        import routing, terrain
        usual = 3.0 * (level - sim.level)
        try: h = terrain.get_terrain_height(sim.position.x, sim.position.z, routing.SurfaceIdentifier(services.current_zone_id(), level, routing.SurfaceType.SURFACETYPE_WORLD)) - y
        except Exception: h = usual
        # (where the floor has a hole, the ground is what comes back)
        return y + (h if 0.5 < h / usual < 2 else usual)
    def floor(self, p, by):
        """a player looks one floor up or down; 0 = back to the Sim's"""
        sim = self.sim(p)
        if sim is None: return
        now = self.level(p, sim)
        if by:
            have = {sim.level, 0} | {getattr(o, 'level', 0) for o in list(services.object_manager().values()) if not o.is_hidden() and o.is_on_active_lot()}
            to = now + by
            if not max(-4, min(have)) <= to <= min(5, max(have)): return self.tell(p, 'This is the top floor' if by > 0 else 'This is the lowest floor')
            self.tell(p, 'Floor %d' % (to + 1) if to >= 0 else 'Basement' if min(have) == -1 else 'Basement %d' % -to)
        else: to = sim.level
        self.view[p] = None if to == sim.level else to
        self.lift[p] = '' if self.view[p] is None else 'F\t%f' % (self.height(sim, to) - sim.position.y)
        self.aim[p], self.hover[p] = None, ''

    # --- pointing at things
    def ground(self, sim, a, d, level):
        """where the pointer's line meets the floor the player looks at"""
        import terrain, routing
        y, p = self.height(sim, level), None
        s = sim.routing_surface if level == sim.level else routing.SurfaceIdentifier(services.current_zone_id(), level, routing.SurfaceType.SURFACETYPE_WORLD)
        for _ in range(4):
            if d[1] > -0.02: return None
            t = (y - a[1]) / d[1]
            p = (a[0] + d[0] * t, y, a[2] + d[2] * t)
            try: y = terrain.get_terrain_height(p[0], p[2], s)
            except Exception: break
        return p
    def pointed(self, p, w):
        """the thing (or None) and the place on the floor under the pointer"""
        import sims4.math
        sim = self.sim(p) or self.helper(p)
        if sim is None: return None, None
        v = [float(x) for x in w[:6]]
        a, d = v[:3], v[3:]
        level = self.level(p, sim)
        floor = self.ground(sim, a, d, level)
        if floor is None: return None, None
        near = []
        for o in list(services.object_manager().values()):
            if o.is_hidden() or not o.visible_to_client or getattr(o, 'level', level) > level: continue     # (floors above are not shown)
            q = o.position
            if q is None: continue
            # nearest pass of the line to the upright middle of the thing
            tall = 1.75 if o.is_sim else 0.0
            if o.is_sim and o.sim_info.is_toddler_or_younger: tall = 0.9
            x, z = q.x - a[0], q.z - a[2]
            flat = d[0] * d[0] + d[2] * d[2]
            along = (x * d[0] + z * d[2]) / flat
            side = abs(x * d[2] - z * d[0]) / math.sqrt(flat)
            if along <= 0 or side > 3.5: continue
            y = a[1] + d[1] * along - q.y           # the line's height over the thing's foot when it passes
            if o.is_sim:
                if side < 0.32 and -0.15 < y < tall + 0.15: near.append((along - 0.4, side, o))
                continue
            f = o.footprint_polygon
            tops = (1.1, 0.8, 0.5, 0.2, 0.05)
            if q.y - floor[1] > 0.7 and o.parent is None:
                # on a wall or the ceiling: the game hides it with the walls, so high ones must not lie before the floor
                flags = self.hung(o)
                if flags & 11 and not flags & 256:
                    if q.y - floor[1] > 1.7: continue
                    tops = (0.4, 0.2, 0.05)
            if f:
                # does the line go through the block over the footprint? try a few heights, highest first
                for h in tops:
                    t = (q.y + h - a[1]) / d[1]
                    if f.contains(sims4.math.Vector3(a[0] + d[0] * t, 0, a[2] + d[2] * t)): near.append((t, 0.0, o)); break
            elif side < 0.28 and -0.12 < y < 0.45: near.append((along - 0.6, side, o))
        end = (floor[1] - a[1]) / d[1] + 0.6
        near = [n for n in near if n[0] < end]
        near.sort(key=lambda n: n[0])
        for n in near[:8]:
            if self.usable(n[2]): return n[2], floor
        return None, floor
    def hung(self, o):
        try:
            import build_buy
            return int(build_buy.get_object_placement_flags(o.definition.id))
        except Exception: return 0
    def usable(self, o):
        if o.is_sim: return True
        if 'object_rug' in type(o).__name__: return False        # a rug is floor
        try: return any(a.allow_user_directed for a in o.super_affordances())
        except Exception: return False
    def name(self, o):
        if o.is_sim: return '%s %s' % (o.sim_info.first_name, o.sim_info.last_name)
        from sims4.localization import LocalizationHelperTuning as H
        return (o.custom_name if o.has_custom_name() else '') or self.words.say(H.get_object_name(o)) or 'This'

    # --- the menus
    def helper(self, p):
        """while a player's Sim is away someone at home stands in for looking and pointing"""
        return self.sim(1 - p) or next(iter(self.household()), None)
    def open(self, p, o, floor, phone=False, person=None):
        import server_commands.interaction_commands as ic
        import sims4.math, routing, objects.terrain
        from interactions.choices import ChoiceMenu
        from server.pick_info import PickInfo, PickType
        c, sim = services.client_manager().get_first_client(), self.sim(p)
        away = sim is None
        if away: sim = self.helper(p)
        if sim is None: return
        if not away and not sim.queue.can_queue_visible_interaction(): return self.tell(p, sim.sim_info.first_name + ' has enough to do')
        menu, zone = ChoiceMenu(sim), services.current_zone_id()
        if phone:
            x = c.create_interaction_context(sim)
            menu.add_potential_aops(sim, x, list(sim.potential_phone_interactions(x)), None)
            target, title = sim, 'Phone'
        elif person is not None:
            # what the game offers for somebody in the list of people one knows
            x = c.create_interaction_context(sim, target_sim_id=person.sim_id)
            there = services.object_manager().get(person.sim_id) or sim
            menu.add_potential_aops(person, x, [a for a in sim.potential_relation_panel_interactions(there, x, picked_item_ids={person.sim_id})
                                                if not any(k in a.affordance.__name__ for k in ('Camera', 'Profile', 'HideRelationship'))], None)
            target, title = sim, person.first_name
        else:
            place = sims4.math.Vector3(*floor)
            surface = routing.SurfaceIdentifier(zone, self.level(p, sim), routing.SurfaceType.SURFACETYPE_WORLD)
            point = objects.terrain.TerrainPoint(sims4.math.Location(sims4.math.Transform(place), surface))
            target = o if o is not None else point
            kind = PickType.PICK_TERRAIN if o is None else PickType.PICK_SIM if o.is_sim else PickType.PICK_OBJECT
            for t in ([o, point] if o is not None and not o.is_sim and not o.is_in_inventory() else [target]):
                s = t.routing_surface or surface
                pick = PickInfo(pick_type=kind, target=t, location=place, routing_surface=s, lot_id=services.active_lot_id() or 0, level=self.level(p, sim), alt=False, control=False, shift=False)
                x = c.create_interaction_context(sim, pick=pick, shift_held=False)
                menu.add_potential_aops(t, x, list(t.potential_interactions(x)), None)
            title = self.name(o) if o is not None else 'Here'
        msg = ic.create_pie_menu_message(sim, menu, 0, ic.PieMenuActions.SHOW_PIE_MENU, target=target)
        why = self.words.say(msg.disabled_tooltip) if msg.HasField('disabled_tooltip') else ''
        if why and not away: return self.tell(p, why)
        items = []
        for i in msg.items:
            off = self.words.say(i.disabled_text) if i.HasField('disabled_text') and not away else ''
            items.append((self.words.say(i.loc_string) or '?', i.id, i.category_key, i.pie_menu_priority, off))
        if not items: return self.tell(p, 'Nothing to do with ' + title)
        self.menu[p] = {'title': title, 'items': items, 'choices': menu, 'path': [], 'sim': sim, 'target': target, 'away': away}
        self.page(p)
    def folder(self, key, m):
        """a category's name and the one it is in"""
        import sims4.resources
        k = services.get_instance_manager(sims4.resources.Types.PIE_MENU_CATEGORY).get(key)
        if k is None: return None, None
        n = k._display_name
        try: n = n(m['sim'], m['target']) if callable(n) else n
        except Exception: n = n() if callable(n) else None
        up = getattr(k, '_parent', None)
        return self.words.say(n) or 'More', (up.guid64 if up is not None else 0)
    def page(self, p):
        m = self.menu[p]
        here, rows, seen = m['path'][-1][0] if m['path'] else 0, [], {}
        for label, i, key, first, off in m['items']:
            k, chain = key, []
            while k and len(chain) < 6:
                n, up = self.folder(k, m)
                if n is None: break
                chain.append((k, n)); k = up
            chain.reverse()
            ids = [c[0] for c in chain]
            if here and here not in ids: continue
            rest = chain[ids.index(here) + 1:] if here else chain
            if rest:
                f = seen.get(rest[0][0])
                if f is None: seen[rest[0][0]] = f = [rest[0][1], 'f%d' % rest[0][0], first, '', 0]; rows.append(f)
                f[4] += 1; f[2] = max(f[2], first)
            else: rows.append([label, 'i%d' % i, first, off, 0])
        rows.sort(key=lambda r: (bool(r[3]), -r[2], not r[4], r[0]))
        m['rows'] = rows
        m['text'] = ['M\t%s' % (m['path'][-1][1] if m['path'] else m['title'])] + ['I\t%s\t%s\t%s\t%d' % (r[1], r[0], r[3], r[4]) for r in rows[:60]]
        m['n'] = self.n
    def tell(self, p, text): self.note[p] = (text, time.time() + 4)

    # --- what the players want
    def order(self, p, w):
        k, w = w[0], w[1:]
        if p == 1: self.busy = True
        sim = self.sim(p)
        if sim is None and k not in ('next', 'speed', 'quick', 'pick', 'back', 'cancel', 'stop', 'hover', 'open', 'jump', 'game', 'done', 'wheel', 'menu') and not (k == 'pick' and self.asks[p]): return
        if k == 'hover':
            o, floor = self.pointed(p, w)
            self.aim[p] = o
            self.hover[p] = self.name(o) if o is not None else ''
        elif k == 'open':
            o, floor = self.pointed(p, w)
            if o is not None: self.open(p, o, floor)
            elif floor and sim is not None: self.go(p, floor)
        elif k == 'here':
            o, floor = self.pointed(p, w)
            if floor: self.open(p, None, floor)
        elif k == 'game': self.lend(p)
        elif k == 'done': self.unlend()
        elif k == 'wheel': self.wheel(p)
        elif k == 'menu': self.pause(p)
        elif k == 'floor': self.floor(p, int(w[0]))
        elif k == 'jump': self.leap(p, [float(x) for x in w])
        elif k == 'quick': self.quick(p)
        elif k == 'stop' and sim is not None:
            for i in list(self.doing(sim)): i.cancel_user(cancel_reason_msg='Couch co-op')
        elif k == 'phone': self.open(p, None, None, True)
        elif k == 'pick' and self.asks[p] is not None:
            services.ui_dialog_service().dialog_respond(self.asks[p][0], int(w[0][1:]))
            self.asks[p] = None
        elif k == 'pick' and self.menu[p]:
            m, i = self.menu[p], w[0]
            if i[0] == 'k': self.menu[p] = None; return self.lend(p, i == 'kF2')
            if i[0] == 'n':
                self.menu[p] = None
                if sim is None:
                    return self.keep(p, (self.SAY[i[1:]], i[1:]))
                return self.solve(p, sim, i[1:])
            if i in ('leave', 'resume'):
                self.menu[p] = None
                if i == 'leave' and p == 1:
                    self.busy = False
                    if self.story() is not None: self.story().story.leave(self.own[1])
                return
            if i[:3] == 'gl:':
                self.menu[p] = None
                if self.story() is not None: self.story().picked(i)
                return
            if i == 'stop': self.menu[p] = None; return self.order(p, ['stop'])
            if i == 'phone': return self.open(p, None, None, True)
            if i in self.CARDS: return self.show_card(p, i)
            if i[:2] == 'gc': self.club[p] = int(i[2:]); return self.show_card(p, 'group')
            if i in ('gstart', 'gend'): return self.gather(p, i == 'gstart')
            if i[:2] in ('b+', 'b-'): return self.trade(p, int(i[2:]), i[1] == '+')
            if i[0] == 'x': return                              # only to read
            if i[0] == 'o':
                o = services.inventory_manager().get(int(i[1:]))
                if o is None: return
                self.menu[p] = None
                at = sim.position
                return self.open(p, o, (at.x, at.y, at.z))
            if i[0] == 'r':
                x = services.sim_info_manager().get(int(i[1:]))
                if x is None: return
                if sim is None: return self.tell(p, 'Your Sim is out')
                self.menu[p] = None
                there = x.get_sim_instance()
                if there is None: return self.open(p, None, None, person=x)
                at = there.position
                return self.open(p, there, (at.x, at.y, at.z))
            if i[0] == 'f':
                name = next((r[0] for r in m['rows'] if r[1] == i), '')
                m['path'].append((int(i[1:]), name)); self.page(p)
            else:
                self.menu[p] = None
                if m.get('away'):
                    label = next(x[0] for x in m['items'] if x[1] == int(i[1:]))
                    return self.keep(p, (label, m['target'].id))
                r = m['choices'].select(int(i[1:]))
                if not r: self.tell(p, self.words.say(r.tooltip()) if getattr(r, 'tooltip', None) else 'That did not work')
        elif k == 'back':
            m = self.menu[p]
            if m and m['path']: m['path'].pop(); self.page(p)
            elif m and m.get('up'): self.show_card(p, m['up'])
            else: self.menu[p] = None
        elif k in ('cancel', 'stop') and sim is None:
            q = self.later.get(self.own[p], [])
            if k == 'stop': q.clear()
            elif q: q.pop()
        elif k == 'cancel':
            q = self.doing(sim)
            if q: q[-1].cancel_user(cancel_reason_msg='Couch co-op')
        elif k == 'next':
            family = [i for i in services.active_household().sim_info_gen() if i.sim_id != self.own[1 - p] and not i.is_baby]
            ids = [i.sim_id for i in family]
            if not [i for i in ids if i != self.own[p]]: self.tell(p, 'Nobody else is free')
            else:
                at = ids.index(self.own[p]) if self.own[p] in ids else -int(w[0]) if int(w[0]) > 0 else 0
                self.own[p] = ids[(at + int(w[0])) % len(ids)]
                self.guess = 0
                self.menu[p] = None
                self.choose()
        elif k == 'speed':
            from clock import ClockSpeedMode as S, GameSpeedChangeSource as W
            g = services.game_clock_service()
            order = [S.PAUSED, S.NORMAL, S.SPEED2, S.SPEED3]
            now = order.index(g.clock_speed) if g.clock_speed in order else 1
            to = int(w[0][1:]) if w[0][:1] == '=' else 1 if w[0] == 'pause' and now == 0 else 0 if w[0] == 'pause' else (now % 3) + 1 if w[0] == 'round' else max(0, min(3, now + int(w[0])))
            g.set_clock_speed(order[to], source=W.GAMEPLAY)
    def lend(self, p, build=False):
        """the game's own screen opens for one player: it shows their Sim, and the clock waits for the other player"""
        from clock import ClockSpeedMode as S, GameSpeedChangeSource as W
        g, c, sim = services.game_clock_service(), services.client_manager().get_first_client(), self.sim(p)
        if self.lent is None: self.lent = (p, self.held[1] if self.held else g.clock_speed, c.active_sim_info.sim_id if c.active_sim_info else 0)
        self.held = None
        g.set_clock_speed(S.PAUSED, source=W.GAMEPLAY)
        # building begins at the house, also when the Sim stands in the street
        self.look = self.n if build else None
        # (a Sim at work can be looked at too)
        i = self.info(p)
        if i is not None: c.set_active_sim_by_id(i.sim_id)
        import camera
        if sim is not None: camera.focus_on_sim(sim, follow=False)
        elif not build: camera.focus_on_lot(lerp_time=0.5)
    def house_view(self):
        """opening the tools stops a moving camera, so it is sent when they are there"""
        if self.look is None: return
        if self.lent is None or self.n - self.look > 300: self.look = None; return
        from clock import GameSpeedChangeSource as W
        if not any('Build Buy' in str(r) for r in services.game_clock_service().speed_controllers[W.UI_MODAL]): return
        import camera
        self.look = None
        camera.focus_on_lot(lerp_time=0.5)
    def unlend(self):
        from clock import GameSpeedChangeSource as W
        if self.lent is None: return
        (_, speed, was), self.lent = self.lent, None
        services.game_clock_service().set_clock_speed(speed, source=W.GAMEPLAY)
        if self.sims[0] or was: services.client_manager().get_first_client().set_active_sim_by_id(self.sims[0] or was)
    def pause(self, p):
        """the menu in the middle of the screen: what the game has in its upper right corner; the clock waits"""
        from clock import ClockSpeedMode as S, GameSpeedChangeSource as W
        if self.menu[p] and self.menu[p].get('pause'): self.menu[p] = None; return
        if self.held or self.lent: return
        g = services.game_clock_service()
        self.held = (p, g.clock_speed)
        g.set_clock_speed(S.PAUSED, source=W.GAMEPLAY)
        self.round(p, 'Paused', [['Resume', 'resume'], ['Build and buy', 'kF2'], ['Map', 'kM'], ['Full game screen', 'k'], ['Save, options and exit', 'kESC']])
        self.menu[p]['pause'] = True
        self.menu[p]['text'][1] = 'P\t%d' % p
    def resumed(self):
        """the menu in the middle is gone: the clock runs as before"""
        if self.held is None or self.menu[self.held[0]] and self.menu[self.held[0]].get('pause'): return
        from clock import ClockSpeedMode as S, GameSpeedChangeSource as W
        (_, speed), self.held = self.held, None
        g = services.game_clock_service()
        if g.clock_speed == S.PAUSED: g.set_clock_speed(speed, source=W.GAMEPLAY)
    CARDS = ('aims', 'skills', 'bag', 'simology', 'people', 'career', 'groups', 'group', 'business', 'tale', 'taxi')
    # any one of these packs is enough: Get Together; Get to Work, Dine Out, Cats & Dogs, For Rent, Businesses & Hobbies
    PACKS = {'groups': ('EP02',), 'business': ('EP01', 'GP03', 'EP04', 'EP15', 'EP18')}
    def owns(self, what):
        """whether the game has a pack that brings this; when it can't be told, the entry stays"""
        try:
            from sims4.common import Pack, is_available_pack
            return any(is_available_pack(getattr(Pack, k)) for k in self.PACKS[what])
        except Exception: return True
    def wheel(self, p):
        """everything the game has screens for; the letters are the game's own keys"""
        i = self.info(p)
        rows = [['Inventory', 'bag'], ['Skills', 'skills'], ['Career', 'career'], ['Relationships', 'people'], ['Aspiration', 'aims'], ['Simology', 'simology'],
                ] + [r for r in (['Social groups', 'groups'], ['Owned business', 'business']) if self.owns(r[1])] + [
                ['Phone', 'phone'], ['Map', 'kM'], ['Build and buy', 'kF2']] + ([[self.story().entry() if hasattr(self.story(), 'entry') else 'Get A Life!', 'taxi' if self.story().story.on else 'tale']] if self.story() is not None else []) + ([['Leave the game', 'leave']] if p == 1 else [])
        self.round(p, i.first_name if i else '', rows)
    # --- the story mod "Get A Life!" (a mod of its own; without it there is no entry for it)
    def story(self):
        return getattr(sys.modules.get('getalife.game'), 'live', None)
    def second_here(self):
        """has a second player done anything since they joined?"""
        return self.busy
    def tale(self, p):
        s = self.story()
        if s is None: self.menu[p] = None; return
        self.card(p, 'taxi' if s.story.on else 'tale', s.card(self.own[p]))
    taxi = tale
    def track(self, p):
        """the goals of the story for one half; the other mod may be newer or older, so its mistakes stay away from ours"""
        f = getattr(self.story(), 'track', None)
        if f is None: return ''
        try: return '\n'.join(f(self.own[p]))
        except Exception:
            if not self.tracks[p]: note()
            return self.tracks[p]
    def goals(self, i):
        """the step of the aspiration a Sim is at: [done, count, target, text] of every goal"""
        t = i.aspiration_tracker
        m = getattr(t, '_active_aspiration', None) if t is not None else None
        out = []
        for o in t.get_objectives(m) if m is not None else ():
            n = o.goal_value()
            out.append([bool(t.objective_completed(o)), t.get_objective_count(o) or 0, n, self.words.say(o.display_text(i, n)), o.is_goal_value_money, o.guid64])
        return m, out
    def aims(self, p):
        """the goals of the Sim's aspiration, in the player's own half"""
        i = self.info(p)
        m, goals = self.goals(i) if i else (None, [])
        if m is None: self.menu[p] = None; return self.tell(p, '%s has no aspiration yet' % (i.first_name if i else 'Nobody'))
        a = i.primary_aspiration
        steps = [k for k, v in a.aspirations.items() if v is m] if a is not None and hasattr(a.aspirations, 'items') else []
        name = self.words.say(m.display_name)
        text = ['M\t' + (self.words.say(a.display_text) if a is not None else name), 'U\t%s \u00b7 %s points\tOpen' % ('Step %d of %d' % (int(steps[0]), len(a.aspirations)) if steps else name, format(int(i.get_satisfaction_points()), ','))]
        for done, c, n, t, money, _ in goals:
            c = int(max(c, 0))
            text += ['I\tx\t%s\t\t0' % t, 'O\t%d\t\t%s' % (100 if done else 100 * c / n if n else 0, '\ue73e' if done else '' if n <= 1 else c if c < 1000 else '%dk' % (c // 1000))]
        self.card(p, 'aims', text, 'kG')
    def skills(self, p):
        """the level of every skill the Sim has practised, and how far the next one is"""
        i = self.info(p)
        got = []
        for s in i.all_skills() if i else ():
            n, v = int(s.get_user_value()), s.get_value()
            if s.hidden or s.is_initial_value and n < 2: continue
            top = n >= s.max_level
            a, b = (0, 1) if top else (s.get_skill_value_for_level(n), s.get_skill_value_for_level(n + 1))
            got.append((-n, self.words.say(s.stat_name), 100 if top else max(0, min(99, 100 * (v - a) / (b - a))) if b > a else 0, top))
        if not got: self.menu[p] = None; return self.tell(p, '%s has no skills yet' % (i.first_name if i else 'Nobody'))
        text = ['M\t%s’s skills' % i.first_name, 'U\t\tOpen']
        for n, name, part, top in sorted(got): text += ['I\tx\t%s\t\t0' % name, 'O\t%d\t\t%d' % (part, -n)]
        self.card(p, 'skills', text, 'kL')
    def bag(self, p):
        """what the Sim carries; choosing something shows what can be done with it"""
        sim = self.sim(p)
        if sim is None: self.menu[p] = None; return self.tell(p, 'The bag is with your Sim')
        got = {}
        for o in sim.inventory_component.visible_storage:
            n = self.name(o)
            try: many = o.stack_count()
            except Exception: many = 1
            a = got.setdefault(n, [0, o.id, o.definition.id]); a[0] += many
        if not got: self.menu[p] = None; return self.tell(p, '%s carries nothing' % sim.sim_info.first_name)
        text = ['M\t%s\u2019s inventory' % sim.sim_info.first_name, 'U\t\tUse']
        for n, (many, i, d) in sorted(got.items(), key=lambda x: x[0].lower()): text += ['I\to%d\t%s\t\t0' % (i, n + (' \u00d7%d' % many if many > 1 else '')), 'E\t%d' % d]
        self.card(p, 'bag', text, 'kI')
    AGES = {'BABY': 'Newborn', 'YOUNGADULT': 'Young adult'}
    # what the game shows on its Simology page, in this order: kind of trait, its sign, the small line under it
    TRAITS = (('ASPIRATION', 'xplus', 'Bonus trait'), ('GAMEPLAY', 'xplus', 'Earned trait'), ('LIFESTYLE', 'xplus', 'Lifestyle'), ('UNIVERSITY_DEGREE', 'xplus', 'Degree'),
              ('FEAR', 'xfear', 'Fear'), ('FOOD_RESTRICTION', 'xplus', ''), ('LIKE', 'xlike', ''), ('DISLIKE', 'xnot', ''))
    def simology(self, p):
        """age, mood, character, and what the Sim likes"""
        i = self.info(p)
        if i is None: self.menu[p] = None; return
        text = ['M\t%s\u2019s Simology' % i.first_name, 'U\t\tOpen']
        age = self.AGES.get(i.age.name, i.age.name.capitalize())
        try: left = int(math.ceil(i.days_until_ready_to_age())) if i.can_age_up() else None
        except Exception: left = None
        text += ['I\txage\t%s\t\t0' % age] + (['D\t' + ('Birthday any day now' if left <= 0 else 'Next birthday in %d day%s' % (left, '' if left == 1 else 's'))] if left is not None else [])
        sim = self.sim(p)
        if sim is not None:
            m = sim.get_mood()
            try: m = self.words.say(m.mood_names[0]() if m.mood_names else None)
            except Exception: m = ''
            if m: text += ['I\txmood\t%s\t\t0' % m, 'D\tMood']
        seen = set()
        def trait(t, sign, say):
            try: n = self.words.say(t.display_name(i) if callable(t.display_name) else t.display_name)
            except Exception: n = ''
            if not n or n in seen: return None
            seen.add(n)
            return (n, ['I\t%s\t%s\t\t0' % (sign, n)] + (['D\t' + say] if say else []))
        for t in i.trait_tracker.personality_traits: text += (trait(t, 'xtrait', '') or (0, []))[1]
        have = list(i.trait_tracker.equipped_traits)
        for kind, sign, say in self.TRAITS:
            for n, l in sorted(x for x in (trait(t, sign, say) for t in have if getattr(t.trait_type, 'name', '') == kind) if x): text += l
        self.card(p, 'simology', text, 'kY')
    # --- social groups (the game's clubs)
    def clubs(self, i):
        s = services.get_club_service()
        return sorted(s.get_clubs_for_sim_info(i), key=lambda c: self.words.say(c.name).lower()) if s is not None else []
    def groups(self, p):
        """the clubs the Sim belongs to; choosing one shows it"""
        i = self.info(p)
        got = self.clubs(i) if i else []
        if not got: self.menu[p] = None; return self.tell(p, '%s is in no social group' % (i.first_name if i else 'Nobody'))
        text = ['M\t%s\u2019s social groups' % i.first_name, 'U\t\tOpen']
        for c in got:
            n = len(c.members)
            say = (['Together now'] if c.get_gathering() is not None else []) + (['Leader'] if c.leader is i else []) + ['%d member%s' % (n, '' if n == 1 else 's')]
            text += ['I\tgc%d\t%s\t\t0' % (c.club_id, self.words.say(c.name) or 'Group'), 'D\t' + ' \u00b7 '.join(say)]
        self.card(p, 'groups', text)
    def group(self, p):
        """one club: meeting, what its members like to do together, and who they are"""
        i = self.info(p)
        c = next((c for c in self.clubs(i) if c.club_id == self.club[p]), None) if i else None
        if c is None: return self.groups(p)
        text = ['M\t' + (self.words.say(c.name) or 'Group')]
        try:
            from clubs.club_tuning import ClubTunables
            n = int(c.bucks_tracker.get_bucks_amount_for_type(ClubTunables.CLUB_BUCKS_TYPE))
            text.append('U\t%s club points\tChoose' % format(n, ','))
        except Exception: text.append('U\t\tChoose')
        if c.get_gathering() is not None: text += ['I\tgend\tEnd the gathering\t\t0']
        else:
            why = 'Your Sim is out' if self.sim(p) is None else '' if self.may_gather(c) else 'Not possible at this place'
            text += ['I\tgstart\tStart a gathering here\t%s\t0' % why]
        for good in (True, False):
            for r in c.rules:
                n = self.words.say(getattr(r.action, 'name', None)) if r.is_encouraged == good else ''
                if n: text += ['I\t%s\t%s\t\t0' % ('xlike' if good else 'xnot', n), 'D\t' + ('They do this together' if good else 'Not welcome here')]
        got = []
        for x in c.members:
            if x is i: continue
            say = (['Leader'] if c.leader is x else []) + (['Here now'] if x.get_sim_instance() is not None else [])
            got.append((c.leader is not x, '%s %s' % (x.first_name, x.last_name), x.sim_id, say))
        for _, n, k, say in sorted(got): text += ['I\tr%d\t%s\t\t0' % (k, n)] + (['D\t' + ' \u00b7 '.join(say)] if say else [])
        self.card(p, 'group', text, up='groups')
    def may_gather(self, c):
        try: return bool(c.is_zone_valid_for_gathering(services.current_zone_id()))
        except Exception: return False
    def gather(self, p, on):
        """starts or ends a gathering, the way the game's own club page does"""
        i, s = self.info(p), services.get_club_service()
        c = next((c for c in self.clubs(i) if c.club_id == self.club[p]), None) if i else None
        if c is None: return
        now = c.get_gathering()
        if on and now is None:
            if self.sim(p) is None: return self.tell(p, 'Your Sim is out')
            if not self.may_gather(c): return self.tell(p, 'They can\u2019t meet at this place')
            s.start_gathering(c, host_sim_id=i.sim_id, invited_sims=(i,))
            self.tell(p, '%s: the gathering begins' % self.words.say(c.name) if c.get_gathering() is not None else 'They can\u2019t meet right now')
        elif not on and now is not None: now._self_destruct()
        self.group(p)
    # --- businesses: that of the Sim, and those of the household
    KIND = {'RETAIL': 'Shop', 'RESTAURANT': 'Restaurant', 'VET': 'Vet clinic', 'RENTAL_UNIT': 'Rental unit', 'SMALL_BUSINESS': 'Small business'}
    def firms(self, i):
        s, got = services.business_service(), []
        if s is None: return got
        own = s.get_business_manager_for_sim(i.sim_id)
        if own is not None: got.append(own)
        # (a small business belongs to one Sim: that of another member is not listed)
        for t in list(s.get_business_trackers_for_household(i.household_id) or ()):
            if t.business_type.name != 'SMALL_BUSINESS': got += [b for b in list(t.business_managers.values()) if b is not own]
        return got
    def firm(self, b):
        """its name, and whether its place is the one the players are at"""
        kind, zone = b.business_type.name, b.business_zone_id
        small = kind == 'SMALL_BUSINESS'
        name = getattr(b, 'name', '') if small else ''
        if not name and zone and not small:
            z = services.get_persistence_service().get_zone_proto_buff(zone)
            name = z.name if z is not None else ''
        return name if isinstance(name, str) and name else self.KIND.get(kind, 'Business'), kind, zone == services.current_zone_id()
    def business(self, p):
        """how the business goes; it can be opened and closed here"""
        i = self.info(p)
        got = self.firms(i) if i else []
        if not got: self.menu[p] = None; return self.tell(p, '%s owns no business' % (i.first_name if i else 'Nobody'))
        cash = lambda v: '%s\u00a7%s' % ('-' if v < 0 else '', format(abs(int(v)), ','))
        def ask(f):
            # each kind of business counts other things; what one doesn't have is left out
            try: return f()
            except Exception: return None
        text = ['M\t%s\u2019s business' % i.first_name if len(got) == 1 else 'M\t%s\u2019s businesses' % i.first_name, 'U\t\tChoose']
        for n, b in enumerate(got):
            name, kind, here = self.firm(b)
            small = kind == 'SMALL_BUSINESS'
            text += ['I\txbiz\t%s\t\t0' % name, 'D\t%s \u00b7 %s' % (self.KIND.get(kind, 'Business'), 'Open now' if b.is_open else 'Closed')]
            if kind == 'RENTAL_UNIT': continue
            if b.is_open: text += ['I\tb-%d\tClose for today\t%s\t0' % (n, '' if here else 'Only at the business')]
            else:
                fee = ask(lambda: int(b.tuning_data.opening_fee)) if small else 0
                may = ask(b.can_open) and ask(lambda: b.is_zone_assigned_allowed(services.current_zone_id())) if small else here
                text += ['I\tb+%d\tOpen the business\t%s\t0' % (n, '' if may else 'Not possible at this place')] + (['D\tCosts ' + cash(fee)] if fee else [])
            level = ask(b.get_business_rank_level) if small else None
            if level is not None: text += ['I\txrank\tRank %d\t\t0' % level]
            stars = None if small else ask(b.get_star_rating)
            if stars is not None: text += ['I\txrank\t%s of 5 stars\t\t0' % ('%g' % stars)]
            worth = ask(b.get_business_value) if small else None
            if worth: text += ['I\txcash\tWorth %s\t\t0' % cash(worth)]
            made, paid, came = ask(lambda: int(b.daily_revenue)), ask(lambda: int(b.get_daily_outgoing_costs())), ask(b.get_session_customers_served) if small else None
            if made is not None and paid is not None: text += ['I\txcash\t%s today\t\t0' % cash(made - paid), 'D\tEarned %s \u00b7 Spent %s' % (cash(made), cash(paid))]
            if came: text += ['I\txpeople\t%d customer%s today\t\t0' % (came, '' if came == 1 else 's')]
            for x in ask(lambda: sorted(b.get_employees_sim_info(), key=lambda x: x.first_name)) or () if small else ():
                if x is not None and x is not i: text += ['I\tr%d\t%s %s\t\t0' % (x.sim_id, x.first_name, x.last_name), 'D\tWorks here']
        self.card(p, 'business', text)
    def trade(self, p, n, on):
        """opens or closes a business"""
        i = self.info(p)
        got = self.firms(i) if i else []
        if n >= len(got) or bool(got[n].is_open) == on: return self.business(p) if got else None
        b, sim = got[n], self.sim(p)
        name, kind, here = self.firm(b)
        small = kind == 'SMALL_BUSINESS'
        if on and small and not (b.can_open() and b.is_zone_assigned_allowed(services.current_zone_id())) or not here and not (on and small): return self.tell(p, 'Not possible at this place')
        if small and not on and self.asks_first(i, b): return
        b.set_open(on)
        if bool(b.is_open) == on: self.tell(p, '%s is %s' % (name, 'open' if on else 'closed'))
        else: self.tell(p, 'It can\u2019t open right now' if on else 'It can\u2019t close right now')
        if self.menu[p]: self.business(p)
    def asks_first(self, i, b):
        """a class or a special day that would be cut short: the game asks before it closes"""
        from small_business.small_business_tuning import SmallBusinessTunables as T
        c = services.client_manager().get_first_client()
        s = services.get_zone_situation_manager().get_situation_by_tag(frozenset([T.HOBBY_CLASS_SITUATION_TAG]))
        if s is not None: b.show_hobby_class_cancel_dialog(i, s, c.id); return True
        day = T.PERK_SETTINGS.customer_appreciation_day
        if day is not None and i.has_buff(day.buff.buff_type): b.show_customer_appreciation_day_cancel_dialog(i); return True
        return False
    def people(self, p):
        """everybody the Sim knows, closest first; choosing one shows what can be done"""
        import sims4.resources
        i = self.info(p)
        if i is None: self.menu[p] = None; return
        s, all_ = services.relationship_service(), services.sim_info_manager()
        love = services.get_instance_manager(sims4.resources.Types.STATISTIC).get(16651)      # the game's romance bar
        got = []
        for k in s.target_sim_gen(i.sim_id):
            x = all_.get(k)
            if x is None: continue
            f = int(round(s.get_relationship_score(i.sim_id, k)))
            l = int(round(s.get_relationship_score(i.sim_id, k, track=love))) if love is not None else 0
            bits = [self.words.say(b.display_name(i, x) if callable(b.display_name) else b.display_name) for b in s.get_depth_sorted_rel_bit_list(i.sim_id, k) if b.visible and b.display_name]
            bits = [b for b in bits if b][:1 if l else 2]
            at = x.get_sim_instance()
            say = ' \u00b7 '.join((['Here now'] if at is not None else []) + bits + (['Romance %d' % l] if l else []))
            got.append((-max(abs(f), abs(l)), '%s %s' % (x.first_name, x.last_name), k, f, say))
        if not got: self.menu[p] = None; return self.tell(p, '%s doesn\u2019t know anybody yet' % i.first_name)
        text = ['M\tPeople %s knows' % i.first_name, 'U\t\tChoose']
        for _, n, k, f, say in sorted(got)[:60]: text += ['I\tr%d\t%s\t\t0' % (k, n), 'O\t%d\t\t%d' % (f, f)] + (['D\t' + say] if say else [])
        self.card(p, 'people', text, 'kR')
    DAYS = ('Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday')
    def career(self, p):
        """work and school: how it goes, when it starts, and what helps"""
        i = self.info(p)
        if i is None: self.menu[p] = None; return
        text = ['M\t%s\u2019s career' % i.first_name, 'U\t\tOpen']
        t = i.aspiration_tracker
        for c in i.careers.values():
            level = c.current_level_tuning
            title = self.words.say(level.get_title(i)) or self.words.say(c.current_track_tuning.get_career_name(i))
            if not title: continue
            text.append('I\txjob\t%s\t\t0' % title)
            try: text.append('O\t%d\t\t%d' % (max(0, min(100, (c.work_performance + 100) / 2 if c.work_performance < 0 else c.work_performance)), c.user_level))
            except Exception: pass
            say = []
            try: pay = c.get_hourly_pay()
            except Exception: pay = 0
            if pay: say.append('\u00a7%d an hour' % pay)
            if c.currently_at_work: say.append('There now')
            else:
                try:
                    a = c.get_next_work_time()[1]
                    h = a.hour()
                    if a.absolute_ticks() > services.time_service().sim_now.absolute_ticks(): say.append('Next: %s %d%s' % (self.DAYS[int(a.day())], h % 12 or 12, ':%02d' % a.minute() * bool(a.minute()) + (' AM' if h < 12 else ' PM')))
                except Exception: pass
            if say: text.append('D\t' + ' \u00b7 '.join(say))
            goals = level.get_aspiration()
            for o in (t.get_objectives(goals) if goals is not None and t is not None else ()):
                n, have, done = o.goal_value(), t.get_objective_count(o) or 0, t.objective_completed(o)
                say = self.words.say(o.display_text(i, n))
                if say: text += ['I\tx\t%s\t\t0' % say, 'O\t%d\t\t%s' % (100 if done else max(0, min(100, 100 * have / n)) if n else 0, '\ue73e' if done else '' if n <= 1 else int(have))]
        if len(text) == 2: text.append('I\txjob\tNo job yet\t\t0')
        self.card(p, 'career', text, 'kJ')
    def show_card(self, p, kind):
        """a card that can't be made (an update changed what it reads) closes; everything else goes on"""
        try: getattr(self, kind)(p)
        except Exception:
            note()
            self.menu[p] = None
            self.tell(p, 'This list does not work with your game version')
    def card(self, p, kind, text, page=None, up=None):
        """a list in the player's own half while time runs on; only the last row leads to the game's own page, which stops the clock"""
        if up: text = text[:1] + [text[1] + '\tBack'] + text[2:]
        if page: text = text + ['I\t%s\tFull page\t\t0' % page, 'D\tPauses the game']
        rows = [[l.split('\t')[2], l.split('\t')[1], 0, '', 0] for l in text if l[0] == 'I']
        self.menu[p] = {'title': '', 'path': [], 'rows': rows, 'items': [], 'sim': self.sim(p), 'n': self.n, 'card': kind, 'up': up, 'text': text}
    def reached(self):
        """a goal of a player's Sim was reached: a short notice in that half"""
        for p in (0, 1):
            i = self.info(p) if self.own[p] else None
            if i is None: continue
            m, goals = self.goals(i)
            now = (i.sim_id, m, {g[5] for g in goals if g[0]})
            was, self.goal[p] = self.goal[p], now
            new = [g[3] for g in goals if g[0] and g[5] not in was[2]] if was and was[:2] == now[:2] else []
            if new: self.tell(p, 'Goal reached: ' + new[0])
    def round(self, p, title, rows):
        self.menu[p] = {'title': title, 'path': [], 'rows': [[r[0], r[1], 0, '', 0] for r in rows], 'items': [], 'sim': self.sim(p), 'n': self.n,
                        'text': ['M\t' + title, 'W'] + ['I\t%s\t%s\t\t0' % (r[1], r[0]) for r in rows]}
    def go(self, p, floor):
        """one press on the floor walks there"""
        n = self.menu[p]
        self.open(p, None, floor)
        m = self.menu[p]
        if not m or m is n: return
        for i in m['choices']:
            a = getattr(i[1], 'aop', i[1])
            if 'gohere' in str(getattr(a, 'affordance', '')).lower().replace('_', '') and not any(r[4] for r in m['items'] if r[1] == i[0]):
                self.menu[p] = None
                m['choices'].select(i[0]); return
    def leap(self, p, w):
        """from the pointer to the next thing in that direction on the player's picture"""
        dx, dy, u, v, tx, ty = w[:6]                        # direction, pointer (-1..1), what fits in the half at distance 1
        R, U, B, E = w[6:9], w[9:12], w[12:15], w[15:18]
        sim, best, keep = self.sim(p) or self.helper(p), None, None
        if sim is None: return
        for o in list(services.object_manager().values()):
            if o is self.aim[p] or o.is_hidden() or not o.visible_to_client or o.position is None or abs(o.position.y - sim.position.y) > 2.2: continue
            q = o.position
            r = (q.x - E[0], q.y + (1.0 if o.is_sim else 0.35) - E[1], q.z - E[2])
            z = -(r[0] * B[0] + r[1] * B[1] + r[2] * B[2])
            if z < 0.5 or z > 40: continue
            x = (r[0] * R[0] + r[1] * R[1] + r[2] * R[2]) / z / tx
            y = (r[0] * U[0] + r[1] * U[1] + r[2] * U[2]) / z / ty
            if abs(x) > 0.93 or abs(y) > 0.9: continue
            ax, ay = (x - u) * tx / ty, y - v
            along, side = ax * dx + ay * dy, abs(ax * dy - ay * dx)
            if along < 0.07 or side > along * 1.3: continue
            cost = along + side * 2.2 - (0.12 if o.is_sim else 0)
            if (best is None or cost < best) and self.usable(o): best, keep = cost, (x, y, o)
        if keep: self.jump[p] = 'J\t%d\t%f\t%f' % (self.n, keep[0], keep[1])
    DEED = {'Hunger': 'eat', 'Energy': 'sleep', 'Bladder': 'toilet', 'Hygiene': 'wash', 'Fun': 'game', 'Social': 'talk'}
    SAY = {'Hunger': 'Eat something', 'Energy': 'Get some sleep', 'Bladder': 'Go to the toilet', 'Hygiene': 'Get clean', 'Fun': 'Have fun', 'Social': 'Talk to someone'}
    def plan(self, p):
        """what a Sim who is away does once back"""
        i = self.info(p)
        if i is None: return
        self.round(p, 'When %s is back' % i.first_name, [[t, 'n' + n] for n, t in self.SAY.items()] + [['Forget it all', 'stop']])
    def info(self, p): return next((i for i in services.active_household().sim_info_gen() if i.sim_id == self.own[p]), None)
    def back(self):
        """starts what was planned for a Sim who came home"""
        for p in (0, 1):
            s, q = self.sim(p), self.later.get(self.own[p])
            if s is None or not q or self.at_work(s.sim_info) or self.doing(s): continue
            label, what = q.pop(0)
            if isinstance(what, str): self.solve(p, s, what); continue
            o = services.object_manager().get(what)
            if o is None: continue
            was, self.menu[p] = self.menu[p], None
            self.open(p, o, (o.position.x, o.position.y, o.position.z))
            m, self.menu[p] = self.menu[p], was
            hit = next((x for x in m['items'] if x[0] == label and not x[4]), None) if m else None
            if hit: m['choices'].select(hit[1])
            else: self.tell(p, '%s can\u2019t do that now: %s' % (s.sim_info.first_name, label))
    def keep(self, p, x):
        q = self.later.setdefault(self.own[p], [])
        if len(q) < 6: q.append(x)
        else: self.tell(p, 'That is enough for later')
    def at_work(self, i):
        try: return any(c.currently_at_work for c in i.careers.values())
        except Exception: return False
    def quick(self, p):
        """how the Sim is, worst first; choosing one makes the Sim take care of it"""
        sim = self.sim(p)
        if sim is None: return self.plan(p)
        v = sorted((c.get_value(), type(c).__name__[7:]) for c in sim.commodity_tracker if type(c).__name__.lower()[7:] in self.NEEDS and type(c).__name__.lower().startswith('motive_'))
        say = self.SAY
        self.round(p, sim.sim_info.first_name + ' could...', [[say.get(n, n), 'n' + n] for x, n in v] + [['Stop everything', 'stop']])
    def solve(self, p, sim, need):
        # the same steps the game takes when a need is clicked with the mouse
        import autonomy.autonomy_request as ar, autonomy.autonomy_modes as am
        from interactions.context import InteractionContext, InteractionBucketType
        from interactions.priority import Priority
        from interactions.aop import AffordanceObjectPair
        stat = next(c for c in sim.commodity_tracker if type(c).__name__ == 'motive_' + need)
        if not sim.queue.can_queue_visible_interaction(): return self.tell(p, sim.sim_info.first_name + ' has enough to do')
        x = InteractionContext(sim, InteractionContext.SOURCE_AUTONOMY, Priority.High, bucket=InteractionBucketType.DEFAULT)
        r = ar.AutonomyRequest(sim, autonomy_mode=am.FullAutonomy, commodity_list=[stat], context=x, consider_scores_of_zero=True, posture_behavior=ar.AutonomyPostureBehavior.IGNORE_SI_STATE, is_script_request=True, allow_opportunity_cost=False, autonomy_mode_label_override='AutoSolveMotive')
        try: got = services.autonomy_service().find_best_action(r)
        except AssertionError: got = None              # the game trips over its own sums when everything is right beside the Sim
        if got is None or not AffordanceObjectPair.execute_interaction(got): self.tell(p, 'Nothing here helps with that')
    def doing(self, sim):
        r = [i for i in sim.get_all_running_and_queued_interactions() if i.visible and i.is_super and not i.is_finishing]
        return r

    # what kind of thing an action is, for its sign; its inner name is English in every language of the game
    # (a sign, whole words of the name; endings like -s and -ing count too)
    KINDS = tuple((k, tuple(w.split())) for k, w in (
        ('love', 'woohoo tryforbaby kiss flirt romance makeout'), ('baby', 'baby infant toddler crib diaper highchair playmat'), ('fire', 'fire fireplace bonfire firepit extinguish'),
        ('sleep', 'sleep nap bed tent hammock'), ('toilet', 'toilet potty outhouse'), ('wash', 'shower bath bathtub wash teeth hottub sauna'), ('swim', 'swim pool pond canoe snorkel'),
        ('sport', 'workout treadmill weight jog yoga punching dance basketball climb skate ski snowboard'), ('cook', 'cook bake grill recipe stove oven'), ('drink', 'drink bar coffee tea juice mixology keg'),
        ('eat', 'eat fridge food snack meal serve feast cake'), ('clean', 'clean trash dish mop puddle laundry vacuum dumpster'), ('repair', 'repair fix upgrade break sabotage'),
        ('fish', 'fish fishing'), ('garden', 'plant garden harvest water bonsai flower weed'), ('phone', 'phone cell cellphone call'), ('mail', 'mailbox mail bill'),
        ('dress', 'vanity mirror outfit dresser clothes wardrobe makeup tattoo'), ('craft', 'craft crafting woodworking knitting papercraft brew candle pottery sew jewelry flowerarranging'),
        ('shop', 'sales shop market stall vendor vending purchase buy store checkout'), ('tv', 'tv watch movie'), ('music', 'stereo music piano guitar violin listen dj organ lullaby sing microphone'),
        ('game', 'computer videogame game chess toy play arcade dartboard foosball doll dollhouse blocks console'), ('book', 'read book bookshelf homework study research telescope microscope'), ('write', 'write writing journal'),
        ('paint', 'paint painting easel draw canvas art camera photo'), ('work', 'career work school job'), ('away', 'leave travel door rabbithole'), ('sit', 'sit seat chair sofa loveseat bench'), ('walk', 'terrain gohere walk move goto go'),
    ) for w in (w,))
    KNOWN = {}
    def kind(self, i):
        name = type(i).__name__
        if name not in self.KNOWN:
            import re
            t = [x.lower() for x in re.findall('[A-Z]?[a-z]+|[A-Z]+(?![a-z])', name)]
            t += [a + b for a, b in zip(t, t[1:])] + [a + b + c for a, b, c in zip(t, t[1:], t[2:])]
            forms = lambda w: (w, w + 's', w + 'ing', w + 'es', w + 'er')
            self.KNOWN[name] = next((k for k, words in self.KINDS if any(f in t for w in words for f in forms(w))), None)
        if self.KNOWN[name]: return self.KNOWN[name]
        return 'talk' if getattr(i, 'is_social', False) or getattr(i.target, 'is_sim', False) else 'other'

    # --- each half's texts
    NEEDS = ('hunger', 'energy', 'bladder', 'hygiene', 'fun', 'social')
    def away(self, p):
        """the player's Sim is not here and nobody else is free"""
        i = self.info(p)
        if i is None: return 'S\tNo Sim free\t\t'
        busy = self.at_work(i)
        out = ['S\t%s\t%s\t' % (i.first_name, 'is at school' if busy and (i.is_child or i.is_teen) else 'is at work' if busy else 'is out')]
        return '\n'.join(out + ['Q\tLater: %s\t%s' % (n[0], self.DEED.get(n[1], 'other')) for n in self.later.get(self.own[p], [])])
    def modal(self):
        """a window of the game that wants an answer is open (its menu, its options...): 1; 2 if we show its question ourselves"""
        from clock import GameSpeedChangeSource as W
        if not any('Build Buy' not in str(r) for r in services.game_clock_service().speed_controllers[W.UI_MODAL]): return 0
        return 2 if any(self.asks) else 1
    def status(self, p):
        sim = self.sim(p)
        g, t = services.game_clock_service(), services.time_service().sim_now
        zone = 'Z\t%d\t%d\t%d\t%d\n' % (services.current_zone_id() & 0x7fffffff, len(services.active_household().name), self.modal(), services.current_zone().is_in_build_buy)
        clock_ = zone + 'C\t%d\t%d\t%d\t%d\t%d' % (t.hour(), t.minute(), int(t.day()), int(g.clock_speed), services.active_household().funds.money)
        if sim is None: return self.away(p) + '\n' + clock_
        v = {}
        for c in sim.commodity_tracker:
            n = type(c).__name__.lower()
            if n.startswith('motive_') and n[7:] in self.NEEDS: v[n[7:]] = (c.get_value() + 100) / 2
        mood = sim.get_mood()
        try: mood = self.words.say(mood.mood_names[0]() if hasattr(mood, 'mood_names') and mood.mood_names else None)
        except Exception: mood = ''
        out = ['S\t%s\t%s\t%s' % (sim.sim_info.first_name, mood, ','.join('%d' % v.get(n, -1) for n in self.NEEDS))]
        out.append(clock_)
        out += ['Q\t%s\t%s' % q for q in ((self.words.say(i.get_name()), self.kind(i)) for i in self.doing(sim)[:9]) if q[0].strip(' .')][:8]
        return '\n'.join(out)
    def dialogs(self):
        """a question the game asks goes to the player whose Sim it is about"""
        d = services.ui_dialog_service()._active_dialogs
        if self.big and self.big[0] not in d: self.big = None
        for p in (0, 1):
            if self.asks[p] and self.asks[p][0] not in d: self.asks[p] = None
        for i, x in list(d.items()):
            if any(a and a[0] == i for a in self.asks): continue
            who = getattr(x.owner, 'sim_id', getattr(x.owner, 'id', 0)) if x.owner is not None else 0
            p = 1 if who and who in (self.sims[1], self.own[1]) else 0
            if self.asks[p]: continue
            m = x.build_msg()
            if m.HasField('picker_data') or m.multi_picker_data.ByteSize() or len(m.text_input): self.big = (i, p); continue
            title, text = self.words.say(m.title) if m.HasField('title') else '', self.words.say(m.text)
            rows = ['I\ti%d\t%s\t\t0' % (r.choice_id, self.words.say(r.text)) for r in m.choices]
            self.asks[p] = (i, '\n'.join(['M\t' + (title or 'Question'), 'T\t' + text] + rows), len(rows))

    def heard(self, d, m):
        """a notice (skill reached, bill arrived...) goes to the half of the Sim it is about"""
        who = getattr(d.owner, 'sim_id', 0) if d.owner is not None else 0
        t = ': '.join(x for x in (self.words.say(m.title) if m.HasField('title') else '', self.words.say(m.text)) if x)
        if len(t) > 190: t = t[:187].rsplit(' ', 1)[0] + '...'
        for p in ((0,) if who and who in (self.sims[0], self.own[0]) else (1,) if who and who in (self.sims[1], self.own[1]) else (0, 1)): self.note[p] = (t, time.time() + 7)
    def old(self):
        """the game was updated and the split does not know it yet: say so once, and leave the game alone"""
        from sims4.localization import LocalizationHelperTuning as L
        from ui.ui_dialog import UiDialogOk as N
        try:
            import sims4.core_services, build_info
            v = str(getattr(build_info, 'version', '') or '')
        except Exception: v = ''
        t = 'Split screen stopped working, probably because The Sims 4 was updated. Your game works as usual. Please report this on the mod\u2019s GitHub page%s so we can fix it%s.' % (' (%s)' % PAGE if PAGE else '', ', and mention game version ' + v if v else '')
        N.TunableFactory().default(services.active_sim_info(), text=lambda *_, **__: L.get_raw_text(t), title=lambda *_, **__: L.get_raw_text('Couch co-op')).show_dialog()
    def tick(self):
        if not self.said and self.n % 40 == 11 and struct.unpack_from('<I', self.m, 2068)[0] == 1:
            self.said = True
            self.old()
        self.choose()
        self.where()
        if self.n % 60 == 7: self.reached()
        for p in (0, 1):
            if self.n % 30 == 3 and self.menu[p] and self.menu[p].get('card'): self.show_card(p, self.menu[p]['card'])
        for p in (0, 1):
            for l in self.asked(p):
                if l: self.order(p, l.split('\t'))
        self.resumed()
        if self.n % 8 == 0: self.dialogs()
        if self.n % 40 == 9: self.back()
        if self.n % 8 == 2: self.house_view()
        if self.n % 8 == 4: self.state = [self.status(0), self.status(1)]
        if self.n % 32 == 6: self.tracks = [self.track(0), self.track(1)]
        for p in (0, 1):
            t = [self.state[p], 'H\t' + self.hover[p]]
            if self.tracks[p]: t.append(self.tracks[p])
            a = self.aim[p]
            if a is not None and a.position is not None: t.append('A\t%f\t%f\t%f' % (a.position.x, a.position.y + (1.0 if a.is_sim else 0.35), a.position.z))
            if self.jump[p]: t.append(self.jump[p])
            if self.lift[p]: t.append(self.lift[p])
            if self.big is not None: t.append('G\t%d' % self.big[1])
            if self.note[p][1] > time.time(): t.append('N\t' + self.note[p][0])
            if self.asks[p] and self.asks[p][2]: t.append(self.asks[p][1])
            elif self.menu[p]: t += self.menu[p]['text']
            self.show(p, '\n'.join(t))

def fresh_words(source, game):
    """the texts are read once from the player's own game, and again after an update"""
    import glob, threading
    out = os.path.join(os.environ['USERPROFILE'], 'SimsCouch', 'words.bin')
    from_ = glob.glob(game + '/Data/Client/Strings_ENG_US.package') + glob.glob(game + '/Delta/*/Strings_ENG_US.package')
    if os.path.exists(out) and all(os.path.getmtime(f) < os.path.getmtime(out) for f in from_): return
    def work():
        try:
            exec(compile(source, 'words.py', 'exec'), {'__name__': 'words', 'GAME': game})
            sys.modules['couch_live'].live.words.load()
        except Exception: note()
    threading.Thread(target=work, daemon=True).start()

def note():
    with open(os.path.join(os.environ['USERPROFILE'], 'SimsCouch', 'errors.txt'), 'a') as f: traceback.print_exc(file=f)

def listen():
    from ui.ui_dialog_notification import UiDialogNotification as N
    old = getattr(N, 'couch_old', None) or N.distribute_dialog
    N.couch_old = old
    def distribute_dialog(self, kind, msg, **kw):
        try: sys.modules['couch_live'].live.heard(self, msg)
        except Exception: note()
        return old(self, kind, msg, **kw)
    N.distribute_dialog = distribute_dialog

def start():
    old = sys.modules.get('couch_live')
    if old is not None and hasattr(old, 'stop'): old.stop()
    me, was, live = sys.modules[__name__], clock.GameClock.tick_game_clock, Couch()
    def tick_game_clock(self, *a, **k):
        r = was(self, *a, **k)
        try: live.tick()
        except Exception:
            live.errors += 1
            if live.errors < 20:
                note()
            # it keeps failing: an update changed something the script needs
            if live.errors == 60 and not live.said:
                live.said = True
                try: live.old()
                except Exception: note()
        return r
    clock.GameClock.tick_game_clock = tick_game_clock
    def stop(): clock.GameClock.tick_game_clock = was
    me.stop, me.live = stop, live
    sys.modules['couch_live'] = me
    listen()
    return live
