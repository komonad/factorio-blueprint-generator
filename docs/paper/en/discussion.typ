#import "template.typ": section, formula

= Discussion <sec:discussion>

== Cell boundaries and factory area <sec:optimality>

Grouping rows into production cells settles many local routing decisions early. Consider a row of foundries feeding adjacent machines directly. Once the relative positions of the rows are known, we can check which transfers are possible and how many pickup sites remain. The placement search then handles flows between cells. When several products share an input, it can redistribute the supply across branches serving different cells.

This decomposition limits how the search can save space. Suppose two rows leave just enough room for a line of shared beacons, but a feed belt occupies the proposed beacon sites. Moving that feed to the opposite face could save a line of beacons and shorten the route. Once the two rows belong to separate cells with fixed internal layouts, the router must work around the feed belt. Translating an entire cell may disrupt connections on its other side. Finding the shared arrangement requires changing both cells together.

The distinction between occupied and vacant area matters here. On some tasks, the reduction in vacant area relative to the other generator’s block layout outweighed an increase in equipment footprint. In the six-product factory, the remaining space is scattered across many small gaps. Shortening a belt can reduce cost while leaving the enclosing rectangle unchanged whenever the equipment that sets its outer edge stays in place.

In #section(<sec:paired>), route length identifies a boundary where two rows exchange a single intermediate. With suitable pickup and drop sites, direct insertion can eliminate an entire route. The six-product case also couples beacon sharing, mixed lanes, pipe connections and fluid isolation. The paired experiment does not test joint changes across those boundaries. A small number of pipe ends can hide long underground spans, so we report both entity counts and route lengths.

== Why the search stalls <sec:plateaus>

At a fixed interface of 75 tiles, the generated layout in #section(<sec:release>) extends 17 columns farther than the expert design. Counting occupied tiles alone reverses the comparison. Equipment saves 708 tiles, but the layout leaves 1,983 more vacant. The net difference equals 17 columns of area. It need not contain even one empty column that can be removed intact. The two layouts also use different numbers of inlets. One reference demonstrates a more compact arrangement under similar conditions and cannot measure a general gap between people and solvers.

Suppose two rows both reach the right boundary. Moving either row inward leaves the other at the boundary and earns no reduction in area. Clearing a path for the move may even require a longer belt. The local optimum depends on which changes can occur together. A second limitation concerns the set of possible designs. If a cell requires every return to pass through a chest, no sequence of translations, reorderings or reroutes produces the facing pair in #section(<sec:recyclers>). Joint moves address the first problem. The second requires more ways to connect machines. In #section(<sec:paired>), extending the independent search changed no winner, while changing the transfer relation changed the result for all 64 seeds.

== Working inward from a tighter boundary <sec:outlook>

One experiment would start from a smaller rectangle. Identify the equipment that protrudes and include neighbors coupled through direct insertion, shared beacons, power coverage or belt lanes. Fix the flows and contacts outside that region. Inside it, enumerate orientations, pickup and drop sites, and connections. For a recycler pair the same demand could admit direct transfer, a buffer on one side or buffers on both sides. Pruning the buffered options by inserter count alone could discard a design that handles batches of multiple products.

Dominance in area and cost justifies discarding a candidate only when the external interface, possible continuations and delivery requirements are equivalent. Different contact sites can warrant separate candidates. Exhaustive enumeration in small finite regions would let us check each pruning rule against the feasible set and its optimum. At factory scale, a controlled comparison could assign equal budgets to new starting points, joint rearrangements and new connection types. Useful outcomes include distinct structures, the fraction passing scheduled withdrawal and the remaining range of possible areas. A timed-out rectangle would retain an unknown feasibility status.

== Routing cost of high-volume inputs <sec:identification>

The coal routes in #section(<sec:narrow>) show how exchanging two groups of machines along the length of a factory can change the distance traveled by several belts at once. The equipment bound in #formula(<eq:area-bound>) is insensitive to this change. A score that rewards occupancy alone can even favor a detour.

A placement estimate could account for these flows before detailed routing. At each vertical cut, total the demand for an item on one side and subtract the supply available on that side and any direct transfers across the cut. If a positive balance must arrive by belt, dividing it by belt capacity and rounding up gives a lower bound on the number of belts crossing the cut. Summing these counts over cuts bounds the horizontal distance that belts must cover. Estimating surface area also requires the reach of underground segments and the sites available for their ends.

== What delivery measurements reveal <sec:validity>

Rate-limited withdrawal gives a starting point for tracing a shortage. A growing backlog calls for measuring the flow that each branch receives. When supply catches up, the location of the goods during the gap matters. Stock near the outlet can keep deliveries on time. When finished goods are still in the machine, a larger outlet buffer may have little effect. In the two-product experiment a queue at the drop point let the inserter release a stack before the main belt could accept it.

Static checks detect unreachable lanes and known capacity violations. When several inserters compete for the same slot, an arm’s opportunity to release a stack also depends on when it picked up the previous load. We estimate this capacity from isolated measurements. The model cannot yet predict how often an arm will miss successive slots. Traces localize these conflicts, but choosing where to reroute still requires an analysis of the handoff.

== Scope of the comparisons <sec:applicability>

The first seven tasks exposed supply defects during development. Their reruns test whether the changes resolved those defects. We specified the four tasks in #ref(<sec:holdout>) after freezing the solver. They test a common configuration on railway equipment, power infrastructure, robots and belts. Estimating a population success rate would require a larger sample stratified by process depth, product mix and lane loading.

Continuous imports and withdrawals isolate the factory from storage and transport beyond its boundary. The expert design runs with reconstructed interfaces. Single-step inventory replay holds arrivals fixed, whereas a physical buffer can affect upstream blocking. For that reason we test whole factories with in-game withdrawals. The 32 copies in an array share the same host and game world. Each independent reload supplies one timing observation. Four paired blocks establish the order observed in these runs. A precise estimate of the time difference requires further independent replications.

= Conclusion <sec:conclusions>

Generating a working factory from several product targets requires assigning capacity at the points where it affects delivery. We propagate consumption to branches and lanes before routing and size discharge transfers for each machine’s final beacon coverage afterward. The controlled comparison on Q03 separates their roles. A larger inserter load filled a copper cable lane, yet processing units remained in short supply. Once the search allocated supply by branch demand, both inserter settings met the order. More capacity at a single transfer helps only to the extent that it reaches the branch that needs it.

In-game withdrawal traces distinguish two routing problems. A persistent lack of supply calls for reallocating capacity among branches. When an inserter repeatedly misses an empty belt slot, local storage can change the timing of the handoff. In the two-product experiment a short side belt eliminated the deficit on the affected row and left second-by-second arrivals from the adjacent row unchanged.

On the task where both generators met every deadline, most of the area saving over block placement came from reducing vacant space. Against the expert design, the generated six-product factory cost less to build but left many small gaps. Shortening a single belt rarely moves the row that sets the factory boundary. A promising next step is to reopen the cells on both sides of a congested boundary and choose their feed directions, direct transfers and beacon sites together. Comparing the resulting footprints at a fixed search budget and delivery target would measure how much area this recovers.
