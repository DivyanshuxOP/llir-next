"""Check both LLIR dependency graphs and the proposed action queue."""
import csv
from graphlib import TopologicalSorter
from pathlib import Path

DOCS = Path(__file__).resolve().parents[1] / "docs"


def read(path, width):
    with (DOCS / path).open(encoding="utf-8-sig", newline="") as source:
        rows = csv.DictReader(source)
        if len(rows.fieldnames) != width or len(set(rows.fieldnames)) != width:
            raise ValueError(f"invalid header in {path}")
        items = {}
        for row in rows:
            key = row["ID"]
            if not key or key in items or None in row or None in row.values():
                raise ValueError(f"invalid or duplicate row {key} in {path}")
            items[key] = row
        return items


def validate_graph(rows):
    graph = {}
    for key, row in rows.items():
        deps = set(row["Needs"].replace(",", " ").split()) - {"-"}
        if deps - rows.keys():
            raise ValueError(f"unknown dependencies for {key}: {deps - rows.keys()}")
        graph[key] = deps
    tuple(TopologicalSorter(graph).static_order())


def main():
    gates = read("LLIR_EXECUTION_BACKLOG.csv", 14)
    work = read("LLIR_ECOSYSTEM_BACKLOG.csv", 16)
    queue = read("strategy/GATES.csv", 9)
    validate_graph(gates)
    validate_graph(work)
    proposed = {key for key, row in work.items() if row["Status"] == "Proposed"}
    if proposed != queue.keys():
        raise ValueError(f"refresh action queue: {proposed ^ queue.keys()}")
    linked = set()
    for key, row in work.items():
        related = set(row["Related release gates"].replace(",", " ").split()) - {"-"}
        if related - gates.keys():
            raise ValueError(f"invalid release references for {key}: {related - gates.keys()}")
        if key in queue:
            linked.update(related)
            for field in ("Priority", "Lead role", "Needs", "Related release gates", "Acceptance evidence"):
                if row[field] != queue[key][field]:
                    raise ValueError(f"{key}: stale {field}")
            if any(not v.strip() for v in queue[key].values()):
                raise ValueError(f"{key}: incomplete action")
    planned = {key for key, row in gates.items() if row["Status"] == "Planned"}
    if planned - linked:
        raise ValueError(f"unmapped planned gates: {planned - linked}")
    print(f"OK: {len(gates)} release gates, {len(work)} ecosystem items, "
          f"{len(queue)} proposed actions, {len(planned)} planned gates covered")


if __name__ == "__main__":
    main()
