#import "template.typ": section, formula

= Discussion <sec:discussion>

== Cell boundaries and factory area <sec:optimality>

Grouping rows into production cells settles many local routing decisions early. Consider a row of foundries feeding adjacent machines directly. Once the relative positions of the rows are known, we can check which transfers are possible and how many pickup sites remain. The placement search then handles flows between cells. When several products share an input, it can redistribute the supply across branches serving different cells.

This decomposition limits how the search can save space. Suppose two rows leave just enough room for a line of shared beacons, but a feed belt occupies the proposed beacon sites. Moving that feed to the opposite face could save a line of beacons and shorten the route. Once the two rows belong to separate cells with fixed internal layouts, the router must work around the feed belt. Translating an entire cell may disrupt connections on its other side. Finding the shared arrangement requires changing both cells together.

The distinction between occupied and vacant area matters here. On some tasks, the reduction in vacant area relative to the other generator’s block layout outweighed an increase in equipment footprint. In the six-product factory, the remaining space is scattered across many small gaps. Shortening a belt can reduce cost while leaving the enclosing rectangle unchanged whenever the equipment that sets its outer edge stays in place.

== Routing cost of high-volume inputs <sec:identification>

The coal routes in #section(<sec:narrow>) show how exchanging two groups of machines along the length of a factory can change the distance traveled by several belts at once. The equipment bound in #formula(<eq:area-bound>) is insensitive to this change. A score that rewards occupancy alone can even favor a detour.

A placement estimate could account for these flows before detailed routing. At each vertical cut, total the demand for an item on one side and subtract the supply available on that side and any direct transfers across the cut. If a positive balance must arrive by belt, dividing it by belt capacity and rounding up gives a lower bound on the number of belts crossing the cut. Summing these counts over cuts bounds the horizontal distance that belts must cover. Estimating surface area also requires the reach of underground segments and the sites available for their ends.

== What delivery measurements reveal <sec:validity>

Rate-limited withdrawal gives a starting point for tracing a shortage. A growing backlog calls for measuring the flow that each branch receives. When supply catches up, the location of the goods during the gap matters. Stock near the outlet can keep deliveries on time. When finished goods are still in the machine, a larger outlet buffer may have little effect. In the two-product experiment a queue at the drop point let the inserter release a stack before the main belt could accept it.

Static checks detect unreachable lanes and known capacity violations. When several inserters compete for the same slot, an arm’s opportunity to release a stack also depends on when it picked up the previous load. We estimate this capacity from isolated measurements. The model cannot yet predict how often an arm will miss successive slots. Traces localize these conflicts, but choosing where to reroute still requires an analysis of the handoff.

== Scope of the comparisons <sec:applicability>

The first runs on the seven whole-factory tasks informed changes to branch allocation and discharge. The subsequent runs test whether those changes resolve the observed problems. Estimating success on new tasks requires a separate set of production chains. External supply and withdrawal exclude storage and transport outside the factory. The tests of the expert design use reconstructed interfaces. Inventory replay holds the arrival sequence fixed. A physical buffer can change upstream blocking, so the whole-factory comparison measures withdrawals in the game.

Timing also depends on experimental conditions. The paired interval for Compact relative to the expert design includes zero. Those for Balance and Aligned lie above zero, but the estimated differences fall within the variation observed on repeated loads of the same save. All 32 copies amplify the cost of updating a factory while sharing the same host load and clock changes. Resolving smaller differences calls for more independent reloads on an otherwise idle machine.

= Conclusions <sec:conclusions>

We generate a factory from the delivery rates of several products by using the same demand to constrain branch allocation before routing and individual machine discharge afterward. Working back from consumers gives the load on each shared belt segment and the capacity to preserve at each fork. When a route displaces a shared beacon, the resulting production shortfall changes the cost of using that route. Once beacon positions are fixed, the speed of each machine determines the stack size its inserters must handle. These links allow production capacity to influence the choice between otherwise feasible paths.

In the whole-factory task where both generators delivered on time, most of the area saved over the block layout came from reducing vacant space. Rate-limited withdrawal also exposed a bottleneck that average rates alone can obscure. An inserter and a belt can each have enough capacity yet repeatedly miss the opportunity to transfer a stack. In the two-product experiment a short queue at the affected drop point eliminated the shortfall on that row while leaving the neighboring row’s delivery sequence unchanged.

The generated six-product factory cost less to build than the expert design but occupied a larger rectangle. The search assembles rows into cells and then works mainly by moving cells and rerouting their connections. The feed faces and direct transfers chosen inside each cell restrict how neighboring rows can share beacons and transport corridors. A search across a congested boundary could revise both rows together and jointly choose feed directions, direct transfers and beacon sites. Comparing dimensions and construction cost under the same time budget and delivery requirements would measure the cost of fixing those boundaries early.
