#!/usr/bin/env python3
"""Measures the timetable search on published problems (spec 0062).

    python3 scripts/published-timetables.py XHSTT-2014.xml [ITERATIONS] [SEARCHES]

The archive is the University of Twente's XHSTT-2014, 25 schools of ten countries:
https://www.utwente.nl/en/eemcs/dmmp/hstt/archives/XHSTT-2014/ (not kept in this repo).
Only the schools below fit our rules: each lesson has one class and one teacher, given
beforehand, and may be split into hours. Each is turned into our school, searched by the
code devices run, and the timetable is scored here by the archive's own rules, on their
own and without our cost.
"""

import json
import subprocess
import sys
import xml.etree.ElementTree as ET
from collections import Counter, defaultdict

# Best known cost and proven lower bound, from the archive's overview of 2026-12-16.
BEST = {"BR-SA-00": 5, "BR-SM-00": 51, "BR-SN-00": 35}
KNOWN = {
    "AssignTime", "SplitEvents", "DistributeSplitEvents", "PreferTimes", "SpreadEvents",
    "AvoidClashes", "AvoidUnavailableTimes", "LimitIdleTimes", "ClusterBusyTimes",
}


def refs(node, path):
    return [x.get("Reference") for x in node.findall(path)]


class Instance:
    def __init__(self, xml):
        times = xml.find("Times")
        self.times = [t.get("Id") for t in times.findall("Time")]
        self.groups = defaultdict(list)
        self.days = [d.get("Id") for d in times.find("TimeGroups").findall("Day")]
        for t in times.findall("Time"):
            for g in refs(t, "Day") + refs(t, "TimeGroups/TimeGroup"):
                self.groups[g].append(t.get("Id"))
        self.periods = len(self.times) // len(self.days)
        # Our slots count day by day; so must theirs.
        assert self.times == [t for d in self.days for t in self.groups[d]]
        self.type, self.members = {}, defaultdict(list)
        for r in xml.find("Resources").findall("Resource"):
            self.type[r.get("Id")] = r.find("ResourceType").get("Reference")
            for g in refs(r, "ResourceGroups/ResourceGroup"):
                self.members[g].append(r.get("Id"))
        self.events, self.event_groups = {}, defaultdict(list)
        for e in xml.find("Events").findall("Event"):
            used = refs(e, "Resources/Resource")
            kinds = Counter(self.type[r] for r in used)
            assert kinds == {"Class": 1, "Teacher": 1} and e.find("Time") is None
            self.events[e.get("Id")] = (int(e.findtext("Duration")), used)
            for g in refs(e, "EventGroups/EventGroup") + refs(e, "Course"):
                self.event_groups[g].append(e.get("Id"))
        self.constraints = list(xml.find("Constraints"))
        for c in self.constraints:
            assert self.kind(c) in KNOWN, c.tag
            assert c.findtext("CostFunction") == "Linear"

    @staticmethod
    def kind(c):
        return c.tag.removesuffix("Constraint")

    def resources_of(self, c):
        a = c.find("AppliesTo")
        ids = refs(a, "Resources/Resource")
        for g in refs(a, "ResourceGroups/ResourceGroup"):
            ids += self.members[g]
        return ids

    def events_of(self, c):
        """The events under a rule, one list for each place it applies to."""
        a = c.find("AppliesTo")
        return [self.event_groups[g] for g in refs(a, "EventGroups/EventGroup")] + [
            [e] for e in refs(a, "Events/Event")
        ]

    def times_of(self, c):
        ids = set(refs(c, "Times/Time"))
        for g in refs(c, "TimeGroups/TimeGroup"):
            ids |= set(self.groups[g])
        return ids

    def school(self, name):
        kinds = {k: [r for r, t in self.type.items() if t == k] for k in ("Class", "Teacher")}
        away = defaultdict(set)
        for c in self.constraints:
            if self.kind(c) == "AvoidUnavailableTimes":
                for r in self.resources_of(c):
                    away[r] |= self.times_of(c)
        doubles, days = {}, {}
        for c in self.constraints:
            if self.kind(c) == "DistributeSplitEvents":
                assert c.findtext("Duration") == "2"
                assert c.findtext("Minimum") == c.findtext("Maximum")
                for e in (e for es in self.events_of(c) for e in es):
                    doubles[e] = int(c.findtext("Minimum"))
            elif self.kind(c) == "ClusterBusyTimes":
                for r in self.resources_of(c):
                    days[r] = int(c.findtext("Maximum"))
        slot = lambda t: dict(zip(("day", "period"), divmod(self.times.index(t), self.periods)))
        people = lambda k: [
            {"name": r, "unavailable": [slot(t) for t in sorted(away[r], key=self.times.index)]}
            | ({"max_days": days[r]} if r in days else {})
            for r in kinds[k]
        ]
        lessons = []
        for e, (hours, used) in self.events.items():
            a, b = sorted(used, key=lambda r: self.type[r])
            lessons.append({
                "class": kinds["Class"].index(a), "teacher": kinds["Teacher"].index(b),
                "subject": e, "per_week": hours, "max_per_day": 2,
            } | ({"doubles": doubles[e]} if e in doubles else {"max_per_day": 1}))
        return {
            "name": name, "days": len(self.days), "periods": self.periods,
            "teachers": people("Teacher"), "classes": people("Class"), "rooms": [],
            "lessons": lessons,
        }

    def score(self, slots):
        """The timetable's cost by the archive's rules: (hard, soft, soft by rule)."""
        doubles = set(self.times)
        for c in self.constraints:
            if self.kind(c) == "PreferTimes":
                assert c.findtext("Duration") == "2"
                doubles &= self.times_of(c)
        # An event's hours as they lie: two in a row are one lesson of two hours where the
        # school allows one, all others are lessons on their own.
        parts, busy, n = {}, defaultdict(Counter), 0
        for e, (hours, used) in self.events.items():
            mine = sorted(slots[n : n + hours])
            n += hours
            for s in mine:
                for r in used:
                    busy[r][self.times[s]] += 1
            out, i = [], 0
            while i < len(mine):
                pair = i + 1 < len(mine) and mine[i + 1] == mine[i] + 1
                pair = pair and self.times[mine[i]] in doubles
                pair = pair and mine[i] // self.periods == mine[i + 1] // self.periods
                out.append((self.times[mine[i]], 2 if pair else 1))
                i += 2 if pair else 1
            parts[e] = out
        assert n == len(slots)
        cost = {True: Counter(), False: Counter()}
        for c in self.constraints:
            kind, off = self.kind(c), 0
            low, high = (int(c.findtext(x) or 0) for x in ("Minimum", "Maximum"))
            beyond = lambda n, low, high: max(0, low - n, n - high)
            if kind == "SplitEvents":
                least, most = (int(c.findtext(x)) for x in ("MinimumAmount", "MaximumAmount"))
                shortest, longest = (
                    int(c.findtext(x)) for x in ("MinimumDuration", "MaximumDuration")
                )
                for e in (e for es in self.events_of(c) for e in es):
                    off += beyond(len(parts[e]), least, most)
                    off += sum(not shortest <= d <= longest for _, d in parts[e])
            elif kind == "DistributeSplitEvents":
                long = int(c.findtext("Duration"))
                for es in self.events_of(c):
                    for e in es:
                        off += beyond(sum(d == long for _, d in parts[e]), low, high)
            elif kind == "SpreadEvents":
                for es in self.events_of(c):
                    for g in c.findall("TimeGroups/TimeGroup"):
                        inside = set(self.groups[g.get("Reference")])
                        starts = sum(t in inside for e in es for t, _ in parts[e])
                        off += beyond(
                            starts, int(g.findtext("Minimum")), int(g.findtext("Maximum"))
                        )
            elif kind == "AvoidClashes":
                off = sum(k - 1 for r in self.resources_of(c) for k in busy[r].values())
            elif kind == "AvoidUnavailableTimes":
                off = sum(t in busy[r] for r in self.resources_of(c) for t in self.times_of(c))
            elif kind in ("LimitIdleTimes", "ClusterBusyTimes"):
                for r in self.resources_of(c):
                    count = 0
                    for g in refs(c, "TimeGroups/TimeGroup"):
                        at = [i for i, t in enumerate(self.groups[g]) if t in busy[r]]
                        if kind == "ClusterBusyTimes":
                            count += bool(at)
                        elif at:
                            count += at[-1] - at[0] + 1 - len(at)
                    off += beyond(count, low, high)
            cost[c.findtext("Required") == "true"][kind] += off * int(c.findtext("Weight"))
        return sum(cost[True].values()), sum(cost[False].values()), cost


def main():
    iterations, searches = (sys.argv[2:] + ["10000000", "32"][len(sys.argv) - 2 :])[:2]
    for xml in ET.parse(sys.argv[1]).getroot().iter("Instance"):
        name = xml.get("Id")
        if name not in BEST:
            continue
        instance = Instance(xml)
        ours = json.loads(subprocess.run(
            ["cargo", "run", "-q", "--release", "-p", "timetable", "--example", "solve-school",
             "--", iterations, searches],
            input=json.dumps(instance.school(name)), text=True, capture_output=True, check=True,
        ).stdout)
        hard, soft, cost = instance.score(ours["slots"])
        # Below what is proven possible, the mistake would be in the counting here.
        assert hard or soft >= BEST[name], (name, soft)
        print(f"{name}: hard {hard}, soft {soft} (best known {BEST[name]}); "
              f"hard {dict(+cost[True])}, soft {dict(+cost[False])}; our cost {ours['total']}, "
              f"{ {k: v for k, v in ours['breakdown'].items() if v} }")


if __name__ == "__main__":
    main()
