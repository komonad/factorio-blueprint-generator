#import "template.typ": tabular

= Introduction <sec:intro>

A Factorio blueprint records the positions, recipes, transport links and control circuits of a factory #cite(<blueprint>). We study how to generate compact factories for several simultaneous delivery targets. A material balance determines how often each process must run. Actual delivery also depends on whether the resulting routes carry materials to each consumer on time.

Two lines in our experiments each have a target of 72 items per second. In the first, 14 assembling machines discharge processing units onto a common belt. Each inserter places one item per swing, leaving a single layer on the belt. Its two lanes carry only 60 items per second. In the second, 68 electric furnaces reach the outlet in one second, yet the consumer collects all 72 on time using stock already in transit. Checking aggregate machine capacity misses the first bottleneck. Checking arrivals alone counts the second fluctuation as a shortage.

We carry consumer demand through planning, placement and verification. We first propagate rates upstream to individual rows, branches and belt lanes. We then search over machine placement, shared beacons and routes. Two rows can share a line of speed beacons, but moving a machine to make room for an underground belt exit can take it out of range. After routing, we recompute the capacity of each machine under its actual speed bonuses and select the number and hand size of its output inserters. Finally, a simulated consumer withdraws items at the requested rate. We record outstanding demand at every tick and trace shortages upstream.

#ref(<tab:generator-sealed>) lists the seven whole-factory tasks and their target rates. They cover science packs, electronic components, engines, flying robot frames, furnaces and modules. The two examples above come from Q03 and Q07. We compare blueprint generators on these tasks. A separate set of seven published instances from Patterson et al. #cite(<patterson>) tests the optimal value of the planning model. A two-product experiment held machines and circuits fixed. Changing one row to a short side-loading belt eliminated shortfalls on that row and left the other row’s delivery sequence unchanged.

#import "../generator-data.typ": task-overview
#tabular(
  task-overview(),
  caption: [Product demand and inputs for seven factory tasks],
  note: [Every task imports iron plates, copper plates and plastic bars. Column three lists the remaining imports. The last column counts distinct recipes.],
) <tab:generator-sealed>

At larger scale, #ref(<fig:overview>) shows the generated six-product factory with the shortest interface in #ref(<tab:narrow>). We use a factory designed by Undertow as the human reference. Each science pack must fill one turbo belt stacked four items high, delivering 14,400 items per minute. We decompose the bounding area into occupied and vacant tiles to examine how the arrangement of production cells and the length of the interface edge affect both components.

= Related work <sec:related>

Material-handling distance is a common surrogate for transport cost in facility layout. Burggräf et al. #cite(<layout-review>) review automation in factory layout design and optimization. In Factorio, adding a row of machines between two stationary ports leaves their distance unchanged but may sever the only path into a particular lane. Distance remains useful for ranking incomplete placements. Evaluating a candidate also requires a route through specific tiles.

Reid et al. #cite(<reid>) use parallel simulated annealing for belt routing and interact with the game to evaluate solutions. Patterson et al. #cite(<patterson>) decompose blueprint design into coupled constraint problems, including rate selection, packing, placement and routing. They study how to rule out upstream choices that cannot be extended to a solution. We distinguish failure to connect a pair of ports from intermittent loss of throughput on a connected route. In the latter case a local intervention can be evaluated with all production equipment in place.

SeezoCode’s Factorio layout optimizer v2 #cite(<seezo>) generates importable blueprints from production targets. It allocates production by linear programming, places machines by simulated annealing and routes belts, pipes and power. An outer search tries smaller rectangles after validation. To compare layouts and deliveries, we fix the external materials, aggregate demand per product and the criterion for a shortfall. For the public instances of Patterson et al. #cite(<patterson-model>), we compare production plans and objective values under common constraints.

FactorioCalc #cite(<factorio-calc>) supports symbolic reasoning about factories and their material flows. Metatorio #cite(<metatorio>) uses linear programming to select production plans with alternative machine and module configurations. For physical design we retain each active configuration's share of demand. An on-site furnace and an external inlet can supply the same iron plate, for example. Their separate rates determine the number and placement of lanes needed at each source.

Our placement search uses simulated annealing #cite(<annealing>). The router raises the cost of repeatedly contested resources, following the negotiated congestion strategy of PathFinder #cite(<pathfinder>). The game also introduces connections implicitly. Adjacent pipes may form a common network, and a belt may feed one lane of its neighbor. After routing, we reconstruct the network from the entities that will be built and check lane reachability, material compatibility and capacity.
