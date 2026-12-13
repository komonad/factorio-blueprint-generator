"""Sparse nonnegative production models with exclusive setup choices."""

from __future__ import annotations

from math import inf


class Program:
    def __init__(self):
        self.costs = []
        self.integral = []
        self.upper = []
        self.rows = []

    def variable(self, cost, discrete=False, cap=inf):
        self.costs.append(float(cost))
        self.integral.append(int(discrete))
        self.upper.append(cap)
        return len(self.costs) - 1

    def solve(self, groups, costs=None):
        from scipy.optimize import LinearConstraint
        from scipy.sparse import coo_matrix

        if not self.costs:
            raise ValueError("no feasible production or supply routes")
        entries = [
            (i, j, float(q)) for i, (terms, _, _) in enumerate(self.rows) for j, q in terms.items() if q
        ]
        if not entries:
            raise ValueError("no material balances")
        i, j, coef = zip(*entries, strict=True)
        matrix = coo_matrix((coef, (i, j)), shape=(len(self.rows), len(self.costs))).tocsc()
        constraints = LinearConstraint(
            matrix, [float(v[1]) for v in self.rows], [float(v[2]) for v in self.rows]
        )
        return _exclusive_solution(
            self.costs if costs is None else costs,
            self.integral,
            self.upper,
            constraints,
            [g for g in groups if len(g) > 1],
        )


def _exclusive_solution(obj, integers, upper, constraints, groups):
    """Branch only when a relaxed assignment actually mixes incompatible setups.

    The physical generator uses one machine and module configuration per
    recipe. Excluding one of two nonzero rates covers every admissible
    solution without an arbitrary upper bound on factory size.
    """
    import numpy as np
    from scipy.optimize import Bounds, milp

    best = None
    seen = set()
    pending = [frozenset()]
    while pending:
        banned = pending.pop()
        if banned in seen:
            continue
        seen.add(banned)
        bounds = np.array(upper, dtype=float)
        for key in banned:
            bounds[key] = 0
        result = milp(
            obj,
            integrality=integers,
            bounds=Bounds(0, bounds),
            constraints=constraints,
            options={"mip_rel_gap": 0.0, "time_limit": 15},
        )
        if result.status == 2:
            continue
        if not result.success:
            raise ValueError(f"HiGHS material balance: {result.message}")
        if best is not None and result.fun >= best.fun - 1e-9:
            continue
        for group in groups:
            active = sorted((k for k in group if result.x[k] > 1e-9), key=lambda k: result.x[k])
            if len(active) > 1:
                pending.append(banned | {active[-1]})
                pending.append(banned | {active[0]})
                break
        else:
            best = result
    if best is None:
        raise ValueError(
            "no feasible material balance, check external inputs, limits and co-product outlets"
        )
    return best
