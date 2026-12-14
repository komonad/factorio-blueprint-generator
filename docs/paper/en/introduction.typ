= Introduction <sec:intro>

A _blueprint_ in Factorio records the positions, recipes, transport links and control circuits of a factory #cite(<blueprint>). We study how to construct a working blueprint from available materials and required delivery rates. How closely can the result approach a skilled player's design? Our reference is a factory designed by Undertow for six science packs. Each product must fill one turbo belt stacked four items high, delivering 14,400 items per minute.

Our smallest generated factory costs less to build and occupies fewer tiles with equipment. Its bounding rectangle is nevertheless larger than the expert's. Gaps between groups of machines account for more area than the equipment saves.

Consider where to make electronic circuits. A central plant allows several lines to share the spare capacity of its last machine, at the cost of a route to each consumer. Local production permits direct transfer by inserter but can require extra machines. Even machine capacity depends on placement. Two rows of machines can share a row of speed beacons. Moving a machine to accommodate an underground belt exit can take it out of range and leave the row short of capacity.

A connected route can still miss its target. An inserter may miss an opening on a saturated belt as it swings back to collect a load. A single stack arriving in the next second then leaves a shortfall. On a partially loaded belt, accumulated stock can absorb that variation. We measure arrivals and withdrawals separately to determine when the consumer actually runs short.

We derive machine groups and port demands from a material balance, search over placement, beacon coverage and routing, and use in-game measurements to revise individual transfers. We compare floor occupancy, area, update time and construction cost, and quantify regularity through grid alignment and continuity of beacon rows. A separate experiment varies two discharge paths independently while holding the machines and control circuits fixed.

We compare production planning on seven published instances and blueprint generation on seven multi-product tasks. Assigning supply capacity to individual rows and lanes and sizing transfers after beacon placement yielded layouts that sustained all 19 outlets in the latter set.

= Related work <sec:related>

Material-handling distance is a common surrogate for transport cost in facility layout. Burggräf et al. #cite(<layout-review>) review automation in factory layout design and optimization. In Factorio, adding a row of machines between two stationary ports leaves their distance unchanged but may sever the only path into a particular lane. Distance remains useful for ranking incomplete placements. Evaluating a candidate also requires a route through specific tiles.

Reid et al. #cite(<reid>) use parallel simulated annealing for belt routing and interact with the game to evaluate solutions. Patterson et al. #cite(<patterson>) decompose blueprint design into coupled constraint problems, including rate selection, packing, placement and routing. They study how to rule out upstream choices that cannot be extended to a solution. We distinguish failure to connect a pair of ports from intermittent loss of throughput on a connected route. In the latter case a local intervention can be evaluated with all production equipment in place.

SeezoCode’s Factorio layout optimizer v2 #cite(<seezo>) generates importable blueprints from production targets. It allocates production by linear programming, places machines by simulated annealing and routes belts, pipes and power. An outer search tries smaller rectangles after validation. To compare layouts and deliveries, we specify material sources, outlet quotas and the criterion for a shortfall. For the public instances of Patterson et al. #cite(<patterson-model>), we compare production plans and objective values under common constraints.

FactorioCalc #cite(<factorio-calc>) supports symbolic reasoning about factories and their material flows. Metatorio #cite(<metatorio>) uses linear programming to select production plans with alternative machine and module configurations. For physical design we retain each active configuration's share of demand. An on-site furnace and an external inlet can supply the same iron plate, for example. Their separate rates determine the number and placement of lanes needed at each source.

Our placement search uses simulated annealing #cite(<annealing>). The router raises the cost of repeatedly contested resources, following the negotiated congestion strategy of PathFinder #cite(<pathfinder>). The game also introduces connections implicitly. Adjacent pipes may form a common network, and a belt may feed one lane of its neighbor. After routing, we reconstruct the network from the entities that will be built and check lane reachability, material compatibility and capacity.
