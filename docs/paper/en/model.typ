#import "template.typ": section, formula, resource, tabular

= Problem formulation <sec:problem>

== Scope and units <sec:scope>

An instance specifies demand, allowed sources of supply, production rules and design objectives. In Factorio a _surface_ is a world on which entities can be placed, such as a planet or a space platform. Pressure, gravity and temperature constrain which equipment and recipes are available. Even on a single surface a product can have several recipes, and a recipe can run on several machines. We call a recipe, a machine type and a choice of installed modules a _configuration_. Nearby beacons can further modify the speed of each machine.

The input rates are in units per minute. We use units per simulated second throughout the model, counting solids in items and fluids in game volume units. A simulated second consists of 60 updates, or ticks. We measure the computational cost of an update in wall-clock time per tick. Coordinates are in tiles, with $x$ increasing to the right and $y$ increasing downwards.

Editor Extensions supplies unlimited inputs, output interfaces and external power. Outlets either drain continuously or feed consumers at prescribed rates. For the six-product case the inputs are stone, coal, molten iron, molten copper, water and crude oil. The comparison excludes mining, production of the two molten metals and power generation.

We use two rule sets extracted from Factorio 2.1.25. The #resource("resources/base.json")[base game] contains 217 recipe prototypes and #resource("resources/rules.json")[Space Age] contains 662. These counts include hidden, conditional and placeholder records. Machine categories, surface conditions and the treatment of random products determine which records can enter a plan. The experiments use Space Age equipment and belt stacking. Unless specified otherwise, production machines, beacons, modules and production inserters are of legendary quality. Belts, pipes, chests, combinators and substations are of normal quality. The grid equipment can be selected separately. Productivity research levels for processing units, low density structures, plastic bars and steel plates are $(1,1,0,6)$, respectively.

== Variables and feasibility <sec:decisions>

#ref(<tab:symbols>) distinguishes a production configuration from a physical machine. Several machines may execute the same recipe concurrently. Conversely, a single machine may alternate between recipes, in which case their processing times share one budget.

#tabular(
  table(
    columns: (19%, 56%, 25%),
    inset: (x: 3.5pt, y: 3pt), align: left,
    table.header([Symbol], [Meaning], [Unit or domain]),
    [$I,R,V,S$], [Materials, recipes, configurations, surfaces], [Finite sets],
    [$v=(r,m,p)$], [Recipe, machine type, productivity module count], [$v in V$],
    [$a_(i v),y_(i v)$], [Gross input and effective yield per craft], [Units per craft],
    [$x_v,c_v (k)$], [Planned rate and machine capacity under $k$ beacons], [Crafts per second],
    [$b_i,d_i,u_i$], [External supply, demand and by-product discharge], [Units per second],
    [$n_v$], [Number of machines with configuration $v$], [Machines],
    [$X_e,O_e,F_e$], [Position, orientation and footprint of entity $e$], [Point, direction, tiles],
    [$f_(i ell), C_ell$], [Flow and capacity of directed link $ell$], [Units per second],
    [$D,W,A,rho$], [Depth, interface width, area and occupancy], [Lengths, area, ratio],
    [$Y_(o i t)$], [Delivery of $i$ by copy $o$ in simulated second $t$], [Units],
  ),
  caption: [Notation and units],
  note: [One material unit denotes one item or one unit of fluid.],
) <tab:symbols>

The footprints $F_e (X_e,O_e)$ must be pairwise disjoint. An underground span occupies only its two endpoints on the surface. A separate pairing constraint determines whether these endpoints connect to each other. Each machine must receive the required materials, power and speed bonuses. On some surfaces it also needs protection against freezing or lightning.

Solids move along directed belt lanes and through inserters. Fluids move through connected ports and pipe networks. For each solid transport link with finite capacity,

$ f_(i ell) >= 0, quad sum_(i in I) f_(i ell) <= C_ell . $ <eq:capacity>

A positive flow requires compatible materials and orientations. Flow is conserved at every node except a producer, a consumer or a boundary port. This constraint limits the average rate. We check the network obtained from placed entities in #section(<sec:simplification>) and introduce delivery constraints for individual seconds in #section(<sec:verification>).

== Measures of layout quality <sec:metrics>

Inputs occupy the left edge and outputs the right. Both edge columns are reserved for their respective ports. Inlets carrying the same solid form a contiguous group. Groups may be separated, and the router can choose the order of outlets. For measurement we remove the external supply, sink and power interfaces and ignore decorative paving. Let $F$ be the union of the remaining entity footprints. Take $D$ and $W$ to be the horizontal and vertical lengths of its smallest enclosing axis-aligned rectangle, including both extreme tiles. We record

$
  A &= D W, quad rho = frac(abs(F), D W), \
  K &= sum_(e,q) N_(e q) pi_(e q), quad J = sum_i w_i b_i .
$ <eq:geometry>

We report floor occupancy $rho$, area $A$, update time for an equal number of factories and construction cost $K$. A detour can raise occupancy without reducing area or increasing delivery. Inserter counts describe the equipment, and in-game timing measures computational cost.

The construction index $K$ counts $N_(e q)$ entities or installed modules of type $e$ and quality $q$ at unit price $pi_(e q)$. The default #resource("resources/prices.json")[price schedule] applies factors of 1, 2, 4, 8 and 15 to the five quality grades. A foundry and a tier-three productivity module have base prices of 52 and 38. A legendary foundry with four legendary modules thus costs $15(52+4 times 38)=3060$.

The operating input index $J$ weights the external flows. Each unit of coal or stone carries weight 1, each unit of molten metal or crude oil 0.1 and each unit of water 0.001. These weights are configurable. The two indices can favor different routes even when demand is fixed.

A candidate must first satisfy all hard constraints. The remaining designs can be ranked by a single objective or a sequence of priorities. One composite score, with $H$ inserters and $U$ underground belt pairs, is

$ Psi = A + 30 H + 0.009 K + 4 U . $ <eq:score>

The weights express trade-offs in tile equivalents. One more inserter contributes 30 points and one underground pair contributes four. The #resource("docs/figures/paper-six.csv")[Compact inventory] gives contributions of approximately 16,692, 19,980, 12,307 and 2,388 points in the order shown. The comparison in #section(<sec:geometry>) ranks designs by $A$. To favor narrow interfaces at similar area, we can fix $A_(min)$ at the smallest area found and minimize $W$ among designs satisfying $A <= (1+epsilon) A_(min)$.

== Interfaces between stages <sec:stages>

#import "../pipeline.typ": pipeline

#ref(<fig:pipeline>) follows the decisions from a material plan to a tested layout. When several sources supply one intermediate, each cell port carries its share of the total demand. Once placement fixes port locations, the router uses these shares to size both the common belt and its branches.

A failed static check identifies the cells involved in a conflict. A feasible layout can then undergo an in-game withdrawal test. For a missed withdrawal, inventory and inserter traces along the supply path help locate a transfer to revise. The revised route is checked again. Area, cost and available timing records distinguish the surviving candidates.

#figure(
  pipeline(),
  caption: [Placement and routing feedback during blueprint generation],
) <fig:pipeline>

= Production planning <sec:planning>

== Yield and processing rate <sec:yield>

A productivity module raises yield per craft while slowing the machine. For configuration $v=(r,m,p)$, let $alpha_m$ denote inherent productivity, $beta_r$ the research bonus per level, $l_r$ the research level and $eta$ the gain per normal-quality productivity module. In Space Age the five qualities from normal to legendary have prototype levels $q=0,1,2,3,5$, with multiplier $Q(q)=1+0.3q$ for positive module effects. Write $Q_p$ for the multiplier of the productivity modules. The recipe sets a productivity cap $L_r$ and may exempt part of each output #cite(<recipe>) #cite(<item-product>) #cite(<fluid-product>). The productivity multiplier and effective gross output are

$
  G_v &= 1 + min {L_r, alpha_m + beta_r l_r + p Q_p eta}, \
  y_(i v) &= op("Pr")(i thin bar.v thin r) thin [e_(i r) + (g_(i r) - e_(i r)) G_v] .
$ <eq:productivity>

Here $g_(i r)$ is the quantity conditional on a successful output event, or its conditional mean including any extra fractional output. The exempt amount $e_(i r)$ is recorded as `ignored_by_productivity`. The event probability is one for deterministic products. In the expected-value model, outcomes that share a random draw use the widths of their respective intervals. The marginal means do not capture correlations that affect short-term stocks.

For example, a coal liquefaction cycle consumes 25 units of heavy oil and returns 90, of which 25 are exempt. With $G_v=1.75$ the gross yield is $25+65 times 1.75=138.75$ and the net increase is 113.75. Applying the bonus to all 90 units would overstate the net increase by 18.75. Recording only the net increase would hide the 25 units required for the first cycle. The planner retains both gross quantities as well as their difference.

Let $t_r$ be the base craft time in seconds, $s_m$ the base machine speed and $Q_m$ its quality multiplier. The machine holds $p$ productivity modules and $h_v$ speed modules. Each productivity module imposes a negative speed penalty $delta_p$ independent of quality. Let $delta_s$ and $delta_b$ denote the respective speed bonuses per module in a machine and a beacon, including their own quality multipliers. A beacon has $n_"slot"$ slots, quality level $q_b$, base transmission efficiency $gamma_0$ and increment $gamma_1$ per level. The prototype supplies the profile $phi_k$ for coverage by $k$ beacons #cite(<beacon>). The equivalent number of transmitted modules $B(k)$, speed factor $g_v (k)$ and craft capacity are

$
  B(0) &= 0, quad B(k) = k n_"slot" (gamma_0 + q_b gamma_1) phi_k quad (k>0), \
  g_v (k) &= max {0.2, 1 + p delta_p + h_v delta_s + B(k) delta_b}, \
  c_v (k) &= frac(Q_m s_m, t_r) g_v (k) .
$ <eq:speed>

By default speed modules fill the remaining machine slots. Disabling internal modules sets $p=h_v=0$. Machines that cannot receive beacon effects have $B(k)=0$. For the tier-three modules used here, $eta=0.1$, $delta_p=-0.15$ and the normal-quality speed bonus is 0.5. At uniform legendary quality $Q_p=Q_m=2.5$ and $delta_s=delta_b=1.25$. Evaluating #formula(<eq:speed>) across coverage counts gives the fewest beacons needed for a load. For fuel-driven machines the planner converts nominal power into fuel per craft using the heating value, efficiency and craft rate at nominal coverage.

== Joint products, recirculation and startup <sec:balance>

The net production matrix $M_(i v)=y_(i v)-a_(i v)$ has one row per material and one column per configuration. A single coal liquefaction column supplies heavy oil, light oil and petroleum gas. The heavy oil row also accounts for downstream refining. Conservation requires

$
  sum_(v in V) M_(i v) x_v + b_i = d_i + u_i quad (i in I), \
  x_v >= 0 quad (v in V), quad u_i >= 0, quad 0 <= b_i <= overline(b)_i quad (i in I) .
$ <eq:balance>

Set $overline(b)_i=0$ for any material that cannot be purchased. Without surplus outlets $u_i=0$. When the model permits external disposal of joint products, each positive $u_i$ creates a physical outlet requirement. Recirculating flows such as the return of heavy oil are valid solutions to #formula(<eq:balance>). A closed cycle may still lack the material needed to start.

We initialize $I_0$ with materials supplied at positive external rates. We repeatedly add the outputs of active configurations whose gross inputs are available, stopping at a fixed point.

$
  I_(j+1) = I_j union union.big_(v: x_v > 0 \
  {i: a_(i v)>0} subset.eq I_j) {i: y_(i v)>0} .
$ <eq:reachability>

For each blocked recipe the program reports which quantities are missing for one craft. Several recipes may share the same initial stock, so the sum of those deficits need not be the minimum startup inventory. The subsequent layout stage tests the active solid dependency graph for cycles. Only an acyclic subgraph can be expanded in topological order. A recirculating fluid is represented by a connected pipe network with separate supply and return ports.

== Process selection and installed capacity <sec:capacity-selection>

We construct compatible columns for the chosen surface, remove unreachable inputs and redundant reverse conversions, and trace net suppliers backwards from demand. External materials usually terminate the search. When a joint product can be converted into another useful fluid, its conversion and any additional inputs enter the system as well. Three planning modes differ in the decisions left to the solver.

*Fixed process selection.* The `fixed` mode starts with specified or preferred routes, favoring casting and recipes named after their products. It treats oil processing as a joint production problem. A uniquely determined balance can be solved by rational elimination. If the preferred routes cannot close the balance, the candidate set may expand. Remaining degrees of freedom or surplus outlets lead to a linear program.

*Equipment selection.* The `auto` mode enumerates machine types and productivity module counts. Among configurations with identical material columns, it removes alternatives dominated in both speed and cost. A process with rate $x_v$ uses a continuous load of $x_v slash (lambda c_v (k_0))$ machines at nominal beacon count $k_0$. At most one equipment configuration may be active per recipe.

*Integer capacity.* The `milp` mode fixes a specified or default equipment configuration for each recipe and chooses among process routes. For allowed utilization $lambda$, the machine count must satisfy

$ 0 <= x_v <= n_v lambda c_v (k_0), quad n_v in ZZ_(>=0) . $ <eq:machine-limit>

The defaults are $k_0=8$ and $lambda=1$. Actual coverage is recomputed for each machine during placement. A fractional load, an integer count at nominal speed and the number of machines ultimately placed may all differ. The equipment and integer modes can also operate on different sets of columns.

The planner can minimize the input index $J$ in #formula(<eq:geometry>) or an equipment charge $sum_v pi_v nu_v$ with coefficient $pi_v$ per machine and machine count

$
  nu_v = cases(x_v slash (lambda c_v (k_0)) & quad "continuous load", n_v & quad "integer count") .
$ <eq:machine-cost>

For a machine count we set $pi_v=1$. For an equipment cost we include the machine and its installed modules. Before placement, we estimate the area of a square machine of side $s$ with an access strip as $s(s+7)$, and count one inserter per input type plus one for discharge. To break ties, the planner fixes the recovered primary objective value and minimizes a secondary cost.

The production planning experiments used HiGHS through SciPy #cite(<highs>) for linear and mixed-integer subproblems. If the continuous relaxation activates two mutually exclusive configurations $v_1$ and $v_2$, we branch on $x_(v_1)=0$ and $x_(v_2)=0$. Every admissible solution belongs to at least one child. We cache excluded column sets and prune by the relaxation bound. Each solve had a 15-second limit and a requested relative mixed-integer gap of zero.

The solver identifies active variables at a threshold of $10^(-9)$ and, where necessary, binding capacities at $10^(-8)$. Rational elimination recovers the flows for an exact check against the balance equations and upper bounds. Optimality depends on the candidate columns, numerical tolerances and completion of the branching search.

== A two-product balance <sec:duo>

The #resource("examples/duo.json")[two-product instance] requires 120 automation science packs and 120 logistic science packs per second. We refer to them as red and green packs. With four legendary productivity modules per assembling machine 3, each craft yields two packs. Both recipes must therefore run 60 times per second. The red line consumes 60 iron gear wheels per second. The green line consumes 60 inserters and 60 transport belts per second. The inserters require a further 60 gears. A foundry produces three belts per craft, adding a demand of 20 gears per second.

The combined demand of 140 gears per second requires 56 foundry crafts at 2.5 gears per craft and 560 units of molten iron per second. Including iron plate, copper plate, copper cable and electronic circuits brings external consumption to $10640 slash 11$ units of molten iron and $3360 slash 11$ units of molten copper per second. The balance leaves open how to deliver gears to three different users. One belt with branches and a dedicated foundry beside one consumer can both be consistent with these same totals.
