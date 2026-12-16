#import "../drawing.typ": drawing
#import "template.typ": section, formula, resource, legend

= From material flows to production cells <sec:cells>

== Ports and lane capacity <sec:ports>

To distribute the 140 gears per second in #section(<sec:duo>), we first need to know where each consumer can accept them. A _production cell_ fixes the relative positions of a group of machines, inserters and local transport links. A solid port records the item, rate, position, direction and lane assignment. A fluid port identifies the pipe network to which it belongs. Moving the cell as a unit preserves the flow promised at each port.

A belt moving at $v_b$ tiles per tick offers eight stack positions per tile across its two lanes #cite(<belt>). Let $m_b$ be the permitted stack height on the belt and $h_i$ the item's stack limit. The two-lane capacity and the minimum number of ports for a rate $q$ are

$
  C_(b i) &= 60 dot 8 v_b min {m_b,h_i}, \
  N_(b i) (q) &= ceil(frac(q, C_(b i))) .
$ <eq:belt-capacity>

At a stack height of four, turbo and express belts carry 240 and 180 items per second, respectively. Each product of the two-pack factory fills one lane of a turbo belt. Products with smaller stack limits require their own capacity calculation. We distribute each final demand evenly among its outlets and subdivide it into lane flows bounded by $C_(b i) slash 2$. Fluid outlets terminate distinct pipe networks. Working backwards through the acyclic graph of solids, we collect all downstream requests for an item before assigning its suppliers.

A common machine row accepts up to four solid ingredients on two belts of different tiers. A single item can occupy both lanes, or two items can use one lane each. The input heuristic budgets at most 104 and 78 items per second per lane on the two tiers, capped by the physical limit for that item. This leaves room for pickup and merging on the local input tracks. Output belts can run at full capacity. Neighboring rows may differ in feed side, travel direction and longitudinal offset.

A common feed lane serves rows numbered $1,dots.h,m$ in the direction of travel. If row $j$ takes $q_j$ items/s, the lane immediately upstream of that tap must carry at least $sum_(l=j)^m q_l$ items/s. We accumulate this load from the last tap toward the inlet. At a fork, each branch must serve its own consumers and the common segment must carry their sum. Splitting the flow evenly between rows with unequal loads can starve one row despite sufficient aggregate supply.

== Allocation among sources <sec:sources>

Let $r_1,dots.h,r_s$ be the remaining supplies of a single material and $q_1,dots.h,q_m$ the requests at downstream ports. The balance ensures $sum_j r_j=sum_l q_l$. Supplying each port entirely from one source avoids a merge. To test whether such an assignment exists, we order the requests by decreasing rate, initialize $cal(R)_0={(r_1,dots.h,r_s)}$, and compute

$
  cal(R)_l = { r - q_l bold(e)_j thin bar.v thin r in cal(R)_(l-1), 1 <= j <= s, r_j >= q_l } .
$ <eq:assignment>

Here $bold(e)_j$ is the $j$th unit vector. Partial assignments with identical remaining supplies admit the same completions, so we keep one predecessor per vector. If the next set is empty or exceeds 4,096 states, a greedy procedure tries the smallest source that can satisfy the current request. It can split a two-lane request into equal halves. When one lane needs several sources, the procedure exhausts the largest remaining source and recurses on the deficit. Each merge closes at least one source and preserves the supply totals.

In the #resource("examples/mixed-supply.json")[copper cable instance] on Vulcanus, the target is 240 cables per second and at most 20 copper plates per second are available. Electromagnetic plants convert those plates to 110 cables per second. Foundries use 130 units of molten copper per second to make the other 130. Assigning one source to each 120-item lane would leave one 10 items short and the other 10 over. We split the foundry stream into 120 and 10, merging the latter with the 110 from the electromagnetic plants (#ref(<fig:cable>)).

#figure(
  scope: "column",
  drawing(read("../../figures/paper-cable-en.svg"), single: true, alt: "A metered flow of ten cables per second from the foundries fills the upper lane. Both lanes carry 120 cables per second."),
  caption: [Copper cable allocation on Vulcanus#legend[Ribbon widths show cables per second. Two combinators meter the flow into the lane fed by electromagnetic (EM) plants. The blueprint is attached as `mixed-supply.txt`.]],
) <fig:cable>

== Machine rows and direct insertion <sec:machine-rows>

For an output rate $q$, a proposed beacon count $k$ and a capacity margin $sigma$, the row search can start at $ceil((1+sigma)q slash [y_(i v) c_v (k)])$ machines. It enumerates nearby suppliers, lane groups, spacing and pickup sites. A candidate needs enough accessible perimeter tiles for inserters, fluid connections and any heating contacts.

An inserter can move a product directly from the output inventory of one machine to the input inventory of its neighbor. This _direct insertion_ eliminates an intermediate belt and one handling operation, at the price of fixing the relative positions of the two machines. One consumer can take products from one or two nearby foundries supplied entirely by fluids. A supplier with multiple consumers can instead sit at the center of a cluster or feed opposing rows.

A _motif_ maps port demands and applicability conditions to a footprint, internal connections and exposed ports. A shared feeder, for example, removes an upstream belt while placing two sets of inserters in competition for one stream. The search can replace one motif while retaining the production plan. Recipes with compatible interfaces can use the same motif.

Inserter capacity depends on the transfer. In the #resource("resources/inserters.csv")[calibration experiments], a legendary stack inserter moved 120 items/s between machines, 87.33 items/s from a belt and 80 items/s onto a belt. The corresponding rates for a legendary bulk inserter were 90, 72 and 25.72 items/s.

For inserter type $iota$ and transfer mode $mu$, let $s_(iota mu)$ be the measured service rate and $b_iota$ the nominal hand capacity. For item rates $q_i$ we estimate

$ N_(iota mu) = ceil(frac(sum_i q_i max{1, b_iota slash h_i}, zeta chi s_(iota mu))) . $ <eq:hands>

The original row generator used $zeta=0.83$ by default. Compound cells in Rust default to 0.93. A shared pickup incurs a further factor $chi=0.76$, with $chi=1$ otherwise. The numerator accounts for extra swings when the item stack limit is below the hand capacity. A shared input needs an inserter able to release a partial hand. Filtered, dedicated pickups provide an alternative. Stacked outputs use stack inserters. On slower branches a hand limit of 4, 8 or 12 can reduce waiting for a full load. The service measurements concern isolated transfers. Competition among inserters on the same lane requires a separate test.

== Recipe switching and inventory control <sec:switching>

One machine can alternate between two solid products if the recipes take a single common fluid through matching ports and require the same machine and modules. For demands $q_j$ in items/s and configurations $v_j$, $j in {1,2}$, the fraction of time spent crafting under $k$ beacons is

$ u(k) = sum_(j=1)^2 frac(q_j, y_(j v_j) c_(v_j) (k)) . $ <eq:duty>

The slack $1-u(k)$ must cover changeovers and waiting. For a pair feeding one adjacent machine, we require $u(4) <= 0.58$, at most 62 items/s per product and a ratio of larger to smaller demand of at most two. Two independent outlets require $u(2) <= 0.48$ and a total demand of at most 46 items/s. We first assign pairs to adjacent consumers and debit the corresponding upstream flows, then pair the remaining single-machine supplies. Capacity committed to other composite cells is excluded.

Filtered inserters fill a separate chest for each item. Write $B_j (t)$ for the stock of item $j$ summed over all chests in the cell at tick $t$, and $S_j (t)$ for the recipe signal. The output of a decider combinator becomes available as input one tick later #cite(<decider>). Feedback starts replenishment below $L_j$ and stops at $H_j=2 L_j$. Suppressing $t$ on the right, the request before arbitration is

$ D_j = (B_j < L_j) or (S_j and B_j < H_j) . $ <eq:hysteresis>

A prime denotes the next tick. The fixed priority rule in the archived two- and six-product designs sets $S'_1=D_1$ and $S'_2=D_2 and not S_1$. The controller tested in #section(<sec:switch-check>) adds a critical level $C_j=floor(L_j/2)$. If either stock falls below its critical level, only that recipe is requested on the next tick. Recipe 1 wins a tie. Otherwise,

$
  S'_1 &= D_1 , \
  S'_2 &= D_2 and not S_1 and (B_1 >= L_1) .
$ <eq:switch-priority>

If both inventories fall below their low thresholds on the same tick, the previous signal $S_1$ may still be zero. The second decider cannot yet read $S'_1$, so it also tests $B_1 >= L_1$ to prevent simultaneous grants. A critical shortage of item 2 can interrupt replenishment of item 1 if the first stock is at or above its critical level.

Let $hat(q)_j$ denote the rate used to size each buffer. With an adjacent consumer, both low thresholds are $max(128,ceil(4 max_j hat(q)_j))$. With legendary stack inserters we add a shared third channel above a combined sizing rate of 92 items/s. For other qualities we scale this threshold by the ratio of direct throughput to 120 items/s. Independent outlets use $L_j=max(32,ceil(8 hat(q)_j))$. The factors 4 and 8 are in seconds.

The archived designs use $hat(q)_j=q_j$. An open outlet can draw faster than the target. The new design sizes each independent buffer for the larger of demand and calibrated inserter discharge. For an adjacent consumer of configuration $v$ serving an open outlet, let $r$ be its target craft rate, $y$ its yield and $s$ its discharge capacity in items/s. The sizing rate is

$ hat(q)_j = q_j max {1, frac(min {s slash y,c_v (7)}, r)} . $ <eq:switch-peak>

The ratio $s slash y$ converts discharge capacity to crafts per second. The ordinary electric row constructor considers zero to seven beacons, and buffer sizing uses the upper end of that search range. Placement and routing determine actual coverage. We check changeovers and waiting times at every tick.

== Metering a merge <sec:metering>

The foundries in #ref(<fig:cable>) must divert $10 slash 130$ of their output to the other lane. A symmetric splitter cannot enforce this ratio. We gate one belt segment on the smaller branch, read its contents in pulse mode and use two combinators to keep a running balance.

For target rate $q$, choose $a slash b$ to approximate $q slash 60$ items per tick, with denominator at most $2^(24)-1$, relative error at most $10^(-6)$ and $0 < a slash b <= 2$. Add $a$ units of credit each tick and debit $b$ per observed item. Let $C_t$ denote the balance read by the decider and $n_t$ the delayed count arriving through the pulse and arithmetic stages. The circuit implements

$
  G_t &= cases(C_t + a & quad C_t < 32 b, 0 & quad C_t >= 32 b), \
  C_(t+1) &= G_t - b n_t .
$ <eq:meter>

The belt runs on a positive $G_t$. Resetting the credit at the upper limit bounds the burst that can follow a blockage. For 10 cables/s we use $a slash b=1 slash 6$. The initial credit, pulse delay and reset allow short windows to differ from the nominal rate. At the internal meter the check allows 32 items of accumulated credit and up to 16 in-flight items over two ticks. It tests both signs of the deviation for a branch feeding a full output belt, and only oversupply for an unsaturated outlet. This local allowance does not relax the final delivery criterion.

= Placement and routing <sec:physical>

== An area relaxation and an initial placement <sec:area>

We derive a lower bound on the space required by machines and beacons, omitting transport. Machines receiving beacon effects are square and at least three tiles wide. A beacon occupies $3 times 3$ tiles and affects a $9 times 9$ square. For every machine it affects, choose a $3 times 3$ subsquare of that machine intersecting its range. With the beacon at the origin, the centers of these subsquares are integer points in $[-5,5]^2$ outside $[-2,2]^2$. Partition each axis into $[-5,-3]$, $[-2,0]$, $[1,2]$ and $[3,5]$. The central four boxes lie inside the forbidden square. Each of the twelve remaining boxes contains at most one center, since two subsquares with centers in the same box would overlap. A beacon can therefore serve at most twelve such machines. We can charge at least $9 slash 12$ tiles of beacon area per machine-beacon incidence.

Conversely, eligible beacon centers form a ring three tiles thick around a machine of side $s_v$. Partitioning the ring into four corners and four strips bounds the number of beacons by $4+4ceil((s_v+2) slash 3)$. We cap this by the length of the beacon profile and denote the result by $k_v^max$. Machines without beacon effects have $k_v^max=0$. Let $e_v$ count how many of the two roles, solid input and solid output, the machine requires. Charging half an inserter tile per role allows direct insertion to serve both endpoints of a transfer. A relaxation of the production area is

$
  A_"prod" = sum_v x_v min_(0 <= k <= k_v^max) frac(s_v^2 + 9 k slash 12 + e_v slash 2,c_v (k)) .
$ <eq:area-bound>

The bound allows fractional machine area and omits most transport, control and power hardware. For the fixed plan and equipment of the six-product instance, #formula(<eq:area-bound>) gives 3,484.00 tiles. Requiring a power connection, solid discharge endpoints, minimum interface width and optional construction coverage gives 3,515 tiles after enumeration of integer rectangles. The relaxation omits the corridors connecting cells.

The initial placement consists of parallel strips. Cell dimensions include protruding ports and the number of strips spanned. Cells with long spans and few placement options are placed first. We assign the others according to their expected lengths and boundary requirements. For area minimization the search ranks alternative strip counts by estimated area and overflow, admitting both narrow and nearly square rectangles. Adjacent strips reserve space for shared beacons only where the active machine faces require it. Cells with overlapping horizontal projections induce inequalities of the form $y_j >= y_i + Delta_(i j)$. For a fixed order, longest paths give the smallest vertical coordinates satisfying these separation constraints.

== Searching the order of cells <sec:search>

A state $X$ records the sequence of cells in each strip. Moves include swaps and insertions within and between strips, and reassignment of interchangeable suppliers. Let $D_e (X)$ estimate the length of a solid connection including a penalty for port direction, $H_i (X)$ the half-perimeter of the box enclosing fluid terminals of type $i$, $R(X)$ an optional penalty for dispersed inputs and fluid tree length, and $V(X)$ strip overflow. At fraction $theta$ of the iteration budget, the energy, its change for a proposed move to $X'$ and the acceptance probability are

$
  E_theta (X) &= sum_e omega_e D_e (X)+sum_i lambda_i H_i (X) \
  &quad + R(X)+kappa_theta V(X), \
  Delta E &= E_theta (X')-E_theta (X), \
  p_"acc" &= min {1, exp(-Delta E slash T_theta)} .
$ <eq:anneal>

The weights $omega_e$ and $lambda_i$ apply to solid links and fluid spans. The overflow penalty $kappa_theta$ increases with progress. The usual temperature is $T_theta=90 exp(-6.4 theta)$. With the locality term active, the final quarter raises the penalty and resets the temperature. The search occasionally accepts a cost increase while tracking low-cost orders with zero overflow separately.

Before full routing, the outer search screens a batch of drafts by boundary columns, dimensions, beacon bounds, port directions and short routing trials. It ranks survivors by area, estimated belt and pipe lengths, counts of splitters, inserters and direct transfers, congestion and the number of machine groups with little spare capacity. It removes duplicates by parameters or summary features.

*Revisiting cell choices after routing.* For eligible small factories with several processes, the router sums the length of surface belts, splitters and underground spans carrying each intermediate. A mixed belt contributes to the priority of each material it carries and counts once in the factory total. The search considers direct insertion on the three longest dependencies when the equipment and recipes permit it. Other moves reverse the feed face, split a row or repack the cells. Each change requires a fresh allocation and routing pass. The resulting layout competes with the independent proposal for that trial under the same objective. This feedback requires a routed candidate. A connection that could not be routed provides no such length measurement.

== Shared beacons and connected capacity <sec:beacons>

Once machine positions are fixed, beacon placement is a discrete covering problem with conflicts. Let $z_b$ be a binary variable for a possible beacon position $b$ with footprint $F_b$. Let $a_(j b)$ indicate that machine $j$ lies within range, and let $k_j^0$ be its fixed beacon count. Set $u_t=1$ if a power facility or reserved access path occupies tile $t$, and zero otherwise. We impose

$
  sum_(b:t in F_b) z_b + u_t &<= 1, \
  k_j &= k_j^0 + sum_b a_(j b) z_b .
$ <eq:beacon-cover>

The same $z_b$ can contribute to coverage on both sides of an aisle while incurring its cost once. In the original integer program, joint placement makes substations and beacons compete for tiles. A port with several possible approaches needs at least one of them to remain open.

For a single machine we invert #formula(<eq:speed>) over integer coverage counts. Write $c_j (k)$ for the capacity of machine $j$ with its installed modules. The $t$th additional beacon contributes $Delta c_(j t)=c_j (k_j^0+t)-c_j (k_j^0+t-1)$. For groups, variables $0 <= w_(j t) <= 1$ allocate these increments under the coverage budget.

$
  sum_t w_(j t) &<= k_j - k_j^0, \
  hat(c)_j &= c_j (k_j^0) + sum_t Delta c_(j t) w_(j t) .
$ <eq:speed-steps>

For nonincreasing increments, taking the first segments recovers capacity at integer coverage counts within the expanded range. The speed floor can violate this condition. Consider a cryogenic plant with eight tier-three productivity modules. Normal beacons carrying two normal tier-one speed modules each give $g_v (0),g_v (1),g_v (2)$ of 0.2, 0.4 and 0.64852 by #formula(<eq:speed>). The second increment, 0.24852, exceeds the first, 0.2. Choosing the second segment first in #formula(<eq:speed-steps>) would overestimate capacity under one beacon. With all equipment legendary and modules at tier three, the increments decrease from 5.85 to 2.58875.

Capacities add when several machines supply the same outlet in parallel. A direct insertion chain can exchange material only along its physical connections. Suppose $J_(g l)$ is the set of machines at stage $l$ of chain $g$ and $alpha_(g l)$ converts that stage's craft rate to units of final product. The capacity of parallel chains is

$ C_"group" = sum_g min_l (alpha_(g l) sum_(j in J_(g l)) hat(c)_j) . $ <eq:chain>

Each chain has one output variable bounded by every stage in that chain. For outlets below full load, the strict check also estimates how many complete stacks each machine can release independently. Partial loads held by different inserters remain separate.

The original integer program charges for selected sites, conflicts with routes and capacity slack. It expands the profile up to a total of 20 beacons per machine. The Rust solver evaluates the marginal reduction in group shortfalls at current coverage and favors compatible sites that benefit several groups. Both implementations recompute capacity from the surviving beacons after routing using #formula(<eq:speed>). A capacity-to-demand ratio below 0.99999 triggers reassignment or rejection. This tolerance applies to the static estimate. Delivery is counted in whole items.

Beacon placement also determines the load at each discharge. The Rust implementation chooses the inserter count when constructing a row. After placement and routing, a machine $j$ producing a single solid output $i$ through $n_j$ stack inserters without circuit control imposes a load on the outlet belt. Each inserter must carry $y_(i v)c_v (k_j)/n_j$ items/s. An isolated legendary stack inserter with a hand size of 4, 8, 12 or 16 delivers 30, 53.33, 72 or 80 items/s, respectively. If the original setting falls short, we raise it to the smallest allowed full-stack setting that covers the load, or to the maximum if none does. This keeps the inserters in place and accounts for machines running faster than the row average. The simulation tests for saturation and competition on the actual lane.

== Boundary assignment and negotiated routing <sec:routing>

Contiguous inlets introduce a flow distribution problem. Let $s_j$ be supply and $d_j$ the demand of the corresponding branch in row $j$, ordered from top to bottom. The net flow that must cross the boundary below row $k$ is

$ F_k = sum_(j <= k) (s_j-d_j) . $ <eq:cuts>

A zero value permits the two sides to operate independently. Otherwise the sign gives the required direction. The allocator enumerates starting rows for each group, considers splitters where adjacent branches must exchange material and checks the intermediate rate when a row traverses two splitters. It merges equivalent states by column. Lane assignment, side loading and sequential pickups can realize some connections without splitters. The cut balance prescribes the required transfer, while realized flow also depends on priorities and on whether downstream machines clear the belt.

For a solid link, a routing state consists of a tile and travel direction. A path can continue straight, turn left or right, or make a collinear underground jump. Underground resources are distinguished by belt tier and axis. The maximum distances between endpoints are 5, 7, 9 and 11 tiles for basic, fast, express and turbo belts. The number of intervening tiles is one less in each case. The router checks the nearest compatible endpoint to avoid an unintended pairing.

A fluid net joins several terminals to a pipe tree. We try alternative roots and attachment orders. A surface pipe may connect on any of four sides, whereas an underground endpoint has one exposed face. Reserving adjacency edges as well as tiles prevents different fluids from joining. The router checks machine ports, pipe endpoints and crossing directions. A consumer of a joint refining product can draw first, with an overflow valve sending the remainder to a conversion branch.

In each negotiation round, a resource $r$ has a usage count $n_r$, an initial protection cost and a congestion history $Gamma_r$. A path pays for length, turns, underground segments and the resources it traverses. For contested resources in round $t$, we update the history by

$
  gamma(t) &= 12 + min {floor(t slash 4), 20}, \
  Gamma_r &<- Gamma_r + (n_r-1) gamma(t) quad (n_r>1) .
$ <eq:congestion>

The router releases each selected path and searches for it again at the updated prices. Temporary overlap is allowed in early rounds. At completion every exclusive resource must have at most one user. Where several inserter positions are interchangeable, reserving only a count leaves space for underground endpoints. If a route consumes an indispensable beacon site, we raise the protection cost there or move an inlet group or merge, then repeat routing and beacon assignment.

== Power, construction coverage and heating <sec:infrastructure>

An electric consumer needs at least one tile within the supply area of a pole. The poles must form a connected network subject to wire reach and degree limits. Free placement solves a covering problem and constructs a degree-constrained tree, adding relays where needed. Strict alignment searches for a set of common rows and columns with feasible grid intersections. Adaptive placement alternates between the two axes and penalizes offsets from the main rows and columns as well as diagonal wires. It can move a pole locally around fixed equipment.

For connected construction coverage, we enumerate powered $4 times 4$ roboport positions. The construction radius of 55 tiles determines which tile centers in the rectangle can be reached. The logistic radius of 25 tiles determines whether the roboports form one network. The router can pass transport links below a proposed roboport. On surfaces exposed to lightning, we cover the protected entity centers with lightning rods and remove redundant sites.

On a freezing surface let $P=sum_e P_e$ be the total design heat demand in MW. Each normal-quality heating tower supplies up to 40 MW with fuel-to-heat efficiency 2.5 #cite(<tower>). For a fuel value of $E_f$ MJ per item, the steady demand is $P slash (2.5 E_f)$ items per second. We derive this demand from the final equipment list and account for it separately from recipe fuel.

The heat grid is an orthogonal graph of available tiles. A heating tower injects heat through its sockets. Each device has a set of acceptable contacts around its footprint, including diagonal contacts. The design must connect at least one member of each set to a source. A pipe tile can serve several sets. When the factory makes its own fuel, a starter heats the first transfer and the supply path to the next tower. These contacts also constrain the order in which sections can thaw.

One construction connects devices individually. A second construction starts from the required startup paths, ranks groups by accessibility and grows a forest. A multi-source shortest-path search starts at all admissible contacts of the next uncovered group and ends on an existing branch or a tower socket. It scores added pipe length, additional loads covered and distance to a source. The search compares several group orders, prunes leaves, checks all contacts and retains the least costly feasible forest. This procedure yields an upper bound on the minimum number of pipes.

Let $d$ be the longest distance to a nearest heat source, counting the first heat pipe as one step. In steady flow through a straight pipe with one inlet and one outlet, each tile drops the temperature by 1 °C plus 1 °C per 15 MW transmitted #cite(<heat-pipe>). We express the design load $P_"design"$ in MW. A central tower carries the full load. For distributed heating with on-site fuel production we take the larger of the average load per tower and the highest network-specific exclusive load per tower. The estimated drop per tile and the refueling threshold, in degrees Celsius, are

$
  Delta T &= 1 + P_"design" slash 15, \
  T_"set" &= 10 ceil(frac(T_f + d Delta T + 30,10)) .
$ <eq:heat-threshold>

We add a 30 °C restart margin to the freezing point $T_f=30$ °C and round up to the next multiple of 10 °C. Relay towers responsible for thawing only a local branch use its length. The inserter for each tower reads its temperature and loads fuel while the temperature is below this threshold. A threshold at or above $1000 thin degree "C"$ is rejected. The estimate omits heat storage, redistribution among branches and discrete fuel charges. We therefore reconstruct the heat network from the exported entities and wires, check port continuity, total capacity, fuel access and temperature controls, then measure startup time, fuel use, temperature range and frozen ticks in the game.

== Local simplification and static flow tests <sec:simplification>

Local moves relocate pickups and drop points, shorten outlet paths, remove redundant machines, exchange routes and combine compatible pipe segments. An underground belt with no obstacle between its endpoints is a candidate for replacement by surface belt. We test for new side connections after each replacement and recheck occupancy when underground spans cross. Beacon alignment moves preserve the set of machines served. They favor axial neighbors subject to power, crossing and adjacent-row constraints.

For each traceable external solid we split each belt lane into an entry and an exit with a capacity edge between them. Edges follow the actual belt directions, turns, side loads, underground pairings and splitter connections. Inlets connect to the source and pickup demands to the sink. A first maximum-flow test permits redistribution of work among machines running the same recipe and allows an inserter to choose any reachable lane. Failure of this relaxation gives a cut that localizes a bottleneck. Mixed local and external supply and missing terminal information are reported as gaps in coverage.

A second test assigns demand to individual pickups and applies lane preferences and the simultaneous load of filling machine buffers. This identifies branches with little spare capacity. We measure the effects of inserter timing and changeovers on actual deliveries in the game.
