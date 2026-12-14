#import "../drawing.typ": drawing
#import "template.typ": section, formula, tabular, legend
#import "results.typ"

= Experimental design <sec:experiments>

== Tasks and measurements <sec:protocol>

#ref(<tab:experiments>) summarizes the experimental conditions. The seven whole-factory tasks compare two generators under the same recipes, external supply and delivery targets. The two-product experiment varies each row’s discharge path independently to isolate the effect of a local routing change. The six-product experiments hold output targets fixed and compare the area of generated and human designs. They also measure how shortening the interface changes the space occupied by transport.

The two-product experiment and the earlier six-product study used #ref(<alg:feedback>) with Python for cell construction and Rust for placement search and routing. A separate Rust implementation generated the seven whole-factory designs, the factories under interface limits, the switching experiments, the single-step replication and the cryogenic factories. Each implementation has its own cell library, search policies and budgets.

#figure(
  table(
    columns: (19%, 26%, 28%, 27%),
    inset: (x: 3pt, y: 3.5pt),
    align: left,
    table.header([Task], [Held fixed], [Varied], [Measurements]),
    [Tasks Q01–Q07], [Recipes, imports and demand], [Generator, layout, warm-up], [Area, cost, arrivals, withdrawals and backlog],
    [Steel], [20/s, productivity research at level 6], [Process set and objective], [Molten iron, machine and module costs],
    [Two packs], [120/s each, all equipment except belts], [Discharge at two row ends], [Stack intervals, inventories and delivery each second],
    [Six packs], [240/s each, raw materials and research], [Nine generated designs and a human design], [Area, equipment, cost and delivery],
    [Interface limits], [Six packs, 240/s each], [Interface bound and layout], [Transport, vacant area and delivery],
    [Timing], [32 copies per save], [Layout, reload and order of execution], [Update time for the entire array],
    [Cable], [Input limit and target], [Feed and merge], [Branch and outlet counts],
    [Cryogenic science], [Aquilo, five external inputs], [Heat routing and outlet count], [Thaw time, fuel use and delivery],
  ),
  caption: [Experimental conditions and response variables],
) <tab:experiments>

We also test individual recipes on each compatible surface. We supply every ingredient externally and provide an outlet for every product. The screen requires a modeled machine, at least one product, at most one solid product and no material common to both sides of the recipe. We select the highest integer number of crafts per minute up to 300 that keeps every nominal solid flow within 75% of one belt. Each task allows up to eight layout attempts. After 660 seconds of warm-up on Aquilo or 90 seconds elsewhere, we measure 60 seconds and compare both the mean and the minimum with each outlet's target.

The experiments use Factorio 2.1.25 with Space Age, Quality, Elevated Rails, Recycler, Editor Extensions 2.6.1 and flib 0.17.2. The earlier experiments use Python 3.12.12, SciPy 1.18.1 and NumPy 2.5.5 with placement and detailed routing routines in Rust. In-game probes use Lua. The six-product layouts come from runs under the same game and mod versions.

One observation counts the items delivered at one outlet of one factory during one complete game second. For example, 32 factories with six outlets observed for 166 seconds give $32 times 6 times 166=31","872$ observations. Identical copies can share a production cycle and consecutive seconds may be correlated. These counts measure the incidence and timing of shortfalls.

== Paired discharge experiment <sec:pairing>

For the two products in #section(<sec:duo>) we fix seed 104 and route the first batch in order of estimated cost. Candidate 3 is the first to connect all ports and pass the lane flow check. We preserve its 159 non-belt entities and 23 wires. At the end of each production row we choose between direct discharge (0) and discharge onto a short spur that feeds the main belt from the side (1). In D$x y$, $x$ selects the path for automation science packs (red) and $y$ the path for logistic science packs (green). #ref(<fig:discharge>) shows the two paths on the red row.

#figure(
  drawing(read("../../figures/paper-discharge-en.svg"), alt: "Two discharge paths with the arrival times of individual red science packs"),
  caption: [Two discharge paths and arrival times for red packs#legend[A is upstream, B is the drop tile and C is one tile farther along. Dark ends mark underground entrances and exits. Green dots denote stacks from the spur. Stacks 1 and 2 at outlet D passed A at ticks 231 and 233.]],
) <fig:discharge>

We run each layout alone for 70 seconds after a 120-second warm-up. We then place 32 copies in the same four columns and eight rows, with horizontal and vertical pitches of 384 and 224 tiles. Each array runs for 166 measured seconds after the same warm-up. Each outlet must deliver at least 120 items every second. The attached designs and observations give placements, delivery counts and minimum inventories at both switching cells. Since every count is either 116 or 120, the list `indices_116` suffices to reconstruct the series.

To locate the first gap, we record the end inserter's load, hand position and status, the source machine's output stock and the stack identifiers at each probe every tick #cite(<transport-line>) #cite(<entity>). With tick zero at the end of warm-up, we retain $-1200 <= t <= 4200$ and count deliveries for $1 <= t <= 4200$. The overlap captures upstream passage during warm-up. Travel time is the difference between first sightings at two probes. Stack identifiers are local to a run, so we compare layouts by time and location.

The query `can_insert_at(0.5)` samples room for one item at the midpoint of the far lane on the drop tile. Releasing a whole batch also depends on the motion of the arm and available space elsewhere on the lane.

== Six products and the human reference <sec:six>

The six products are automation, logistic, military, chemical, production and utility science packs. We require 14,400 items per minute of each, or 86,400 in all, using the inputs in #section(<sec:scope>). The nine layouts in the earlier study vary in search budget and priorities for area, interface width, equipment grouping and power distribution.

Undertow aligned the substations on a rectangular grid, used continuous rows of beacons and left room to substitute chemical plants for cryogenic plants. We used the recorded inventory to separate the production area from the test interfaces, then reconstructed the infinite sources, sinks and external power supply. Eight underground belt ends lack a partner inside the accounting boundary. We count each end individually.

For that study we use the same four-by-eight array and 384- and 224-tile pitches. Each plan warms up for 665 seconds. We observe Compact, Slender and the reference continuously for 785 seconds each and the other seven generated designs for 166 seconds each. We disable delivery instrumentation during benchmarks and use separate uninterrupted runs to measure delivery.

== Paired timing measurements <sec:timing>

The game reports `wholeUpdate` in microseconds per tick for the entire surface and array. The initial measurement averages eight windows of 900 ticks following warm-up, without outlet logging. It covers all nine generated layouts and the human reference.

The first repeated experiment includes the nine generated layouts and Offset, a variant with different pole positions. We save each warmed array separately and verify delivery. We add two control entries by reusing the exact saves for Packed and Aligned. A randomly permuted Williams design #cite(<williams>) with seed 3167 balances the order of the 12 reloads. The 24 blocks cover two complete cycles, placing each entry in each position twice. After each reload we discard six game seconds and average the next three ten-second windows. This gives $24 times 12=288$ process observations. We exclude three additional blocks run with detailed profiling.

Let $t_(a j)$ be the mean time for layout $a$ in block $j$. We report the median over the 24 blocks. For a pair, we transform the median of the within-block log ratios to a percentage,

$
  d_j^(a b) &= log (t_(a j) slash t_(b j)), \
  Delta_(a b) &= 100 {exp [op("median")_j (d_j^(a b))] - 1} .
$ <eq:contrast>

where a positive value denotes a longer update for $a$. For the 45 unordered pairs among ten layouts, we invert a two-sided sign test for the median and apply a Bonferroni correction. Let $d_((r))$ denote the $r$th smallest log ratio. We select the largest integer $r$ satisfying

$ 45 dot 2 sum_(k=0)^(r-1) binom(24,k) 2^(-24)<=0.05 . $ <eq:sign-test>

With 24 blocks and 45 pairs, $r=4$. We report the fourth and twenty-first order statistics after the transformation in #formula(<eq:contrast>). The two pairs of identical saves yield 48 absolute log ratios. Their empirical 90th percentile $eta$ sets a repeatability threshold. We report a direction when the entire interval lies outside $[-eta,eta]$ on the log scale. The interval calculation assumes independent blocks and a common median of paired differences. The attached timing records give run order, save identity and window means.

= Results <sec:results>

#include "generators.typ"

== Discharge and gaps between stacks <sec:discharge>

All four two-product factories occupy $66 times 23=1","518$ tiles. They contain 24 production machines, 22 beacons, 48 inserters and 152 surface belt tiles. Each spur adds one pair of underground belt ends and 10 units of construction cost. In #ref(<tab:discharge>) each product has 70 observations in the single factory and $32 times 166=5","312$ in the array. Every shortfall amounts to one missing stack of four, giving 116 items that second.

#figure(
  table(
    columns: (10%, 14%, 21%, 23%, 16%, 16%),
    inset: (x: 3pt, y: 3.5pt),
    align: (left, right, right, right, right, right),
    table.header([Design], [Tunnel pairs], [Single shortfalls (red, green)], [Array shortfalls (red, green)], [Array mean red/s], [Array mean green/s]),
    ..results.discharge,
  ),
  caption: [One-second shortfalls by discharge path],
) <tab:discharge>

With direct discharge, red fell short in six seconds and green in nine. Changing only the red row (D10) eliminated every red shortfall and left the same nine seconds short on green. Changing only the green row (D01) gave the symmetric result. With both spurs (D11), each product reached 120 items every second.

In the longer D00 array run, red missed one stack in 15 seconds and green in 16, with the last events at seconds 155 and 166. All 32 copies had identical shortfall times, giving the counts of 480 and 512 in #ref(<tab:discharge>). All 10,624 observations for D11 were 120.

Two foundries alternate between iron plates and gears for the belt and inserter cells. Minimum stocks were 100 plates and 116 gears at the first cell and 172 and 131 at the second. No monitored consumer reported a shortage. When only the other row's path changed, local observations on the fixed row agreed at all 5,401 sample times, apart from run-specific stack identifiers.

The ideal interval at 120 items per second is two ticks. All 4,185 stacks in D00 took 36 ticks from C to D. On the red row, three intervals lasted three ticks and four lasted four ticks. On the green row, 14 lasted three ticks and two lasted four ticks. All 23 long intervals were present at C. Their positions relative to the one-second window boundaries determine which counts fell short.

In #ref(<fig:discharge>), two stacks cross A at ticks 231 and 233. With direct discharge, the end inserter finishes its previous drop at tick 256, picks up eight items at 260 and returns to the drop point at 264. The lane midpoint accepts insertion at 260 and 261 while the arm is in motion. The stacks reach C at 264 and 267 and D at 300 and 303. Before each of the 23 long intervals, the midpoint was open for two or three consecutive ticks. The arm made no drop in those ticks and the source machine held at least eight items.

With a spur, the stacks that crossed A at the same times reach D at 300 and 302. Their predecessors at 296 and 298 had crossed C on the spur during warm-up, at ticks $-198$ and $-172$. The spur accepted stock well before a gap arrived. In D11 travel from the spur to the outlet ranged from 258 to 554 ticks for red and 254 to 386 for green. Every outlet interval was two ticks, even as the last red inserter's wait for space rose from 3,760 to 3,799 ticks.

#include "switching.typ"

== Area relative to the human reference <sec:geometry>

Under the boundary in #section(<sec:metrics>), Balance occupies the least area among the nine layouts from the earlier study (#ref(<tab:geometry>)). Of these, Compact and Slender have an interface no longer than 78 tiles. Compact is the smaller of the two. #ref(<fig:compact>) locates two of its internal connections.

#tabular(
  table(
    columns: (18%, 13%, 12%, 11%, 11%, 14%, 10%, 11%),
    inset: (x: 2pt, y: 3.5pt),
    align: (left, right, right, right, right, right, right, right),
    table.header([Design], [$D times W$], [Occupancy], [Area], [ms/tick], [Cost index], [Vacant], [Largest void]),
    ..results.joint,
  ),
  caption: [Area, occupancy, cost and update time for six products],
  note: [Areas are in tiles. The reference uses Undertow’s layout with reconstructed test interfaces. Timing is the median for 32 copies in the 24-block replication with the human reference. A dash marks an untested design in that replication.],
) <tab:geometry>

#figure(
  drawing(read("../../figures/paper-compact-en.svg"), alt: "Generated Compact layout with details of direct insertion and a shared row of beacons"),
  caption: [Compact with two-sided supply and a shared beacon row#legend[The left detail shows an electromagnetic plant drawing plates and cable from opposite sides. At right a single row of beacons serves chemical science above and low density structures below. Both details preserve the original orientation. The #link("https://gist.github.com/komonad/3984f7f1a3d9a670b922611f96785047")[public blueprint] is also attached as `compact.txt`.]],
) <fig:compact>

Compact takes three belts of coal and nine of stone, with adjacent inlets for each material. Four pipe inlets supply molten iron, molten copper, water and crude oil at planned rates of 22,697.34, 14,568.01, 2,736.09 and 1,038.29 units per second. In detail A the electromagnetic plant centered at $(72, 7)$ receives iron plates from a foundry on the left through one stack inserter and copper cable from a foundry on the right through three. Both intermediates bypass belts entirely. Detail B shows six of the beacons shared by two rows. The beacon at $(161.5, 11.5)$ reaches an engine assembler above and a foundry making low density structures below. Coordinates are measured in tiles from the upper left of the blueprint.

From top to bottom, the outlets carry logistic, chemical, automation, military, production and utility packs. The full blueprint measures $216 times 78$ tiles. Removing the two interface columns gives the $214 times 78$ production area in the table.

Relative to the reference, Balance occupies 909 fewer tiles with equipment but leaves 1,944 more vacant. The net difference is 1,035 tiles (6.93%). For Compact, 511 fewer occupied tiles and 2,278 more vacant tiles give an excess of 1,767 (11.84%). The largest empty rectangle in Balance covers 92 tiles, smaller than the 145 in the reference. Most of the extra space lies in gaps between cells.

#tabular(
  table(
    columns: (19%, 11%, 9%, 10%, 9%, 10%, 11%, 11%, 10%),
    inset: (x: 2pt, y: 3.5pt),
    align: (left, right, right, right, right, right, right, right, right),
    table.header([Design], [Machines], [Beacons], [Arms], [Direct], [Surface belts], [Tunnel ends], [Splitters], [Pipes]),
    ..results.hardware,
  ),
  caption: [Production and transport equipment for six products],
  note: [Direct transfers are included in the inserter count. Underground belts are counted by endpoint.],
) <tab:hardware>

Compact uses 3,421 belt entities against 2,510 in the reference. The 911 additional entities comprise 645 surface belts, 261 underground ends and five splitters (#ref(<tab:hardware>)). Compact has 119 fewer pipe entities and 19 fewer direct transfers. Balance uses the fewest beacons, reaching 4.09 machines per beacon on average. The reference reaches 4.03 and Compact 3.75. The beacon count depends on machine count and required coverage as well as sharing.

Under #formula(<eq:geometry>), Balance and Compact cost 15.23% and 9.88% less than the reference. Modules in machines and beacons cost 1,002,270 in Compact and 1,117,545 in the reference, a difference of 115,275. Inserters cost 64,560 in Compact against 60,675 in the reference.

The plan common to the nine generated layouts requires $5766740 slash 8151 approx 707.489$ coal and $5800 slash 3 approx 1933.333$ stone per second. A turbo belt carrying four items per stack across both lanes transports 240 items per second. Applying #formula(<eq:belt-capacity>) gives precisely the three coal and nine stone belts in Compact. The reference has four and nine.

In a 120-second single-factory run Compact received 86,400 coal, exactly 720 per second, and consumed 86,433. Inventory supplied the extra 33. It received 233,556 stone and consumed 233,594. The reconstructed reference consumed 790.842 coal and 1,935.608 stone per second on average.

To separate machine idleness from empty space, let $N_(j v)$ count completions on machine $j$ under configuration $v$, including bonus crafts recorded by the game. With $k_j$ effective beacons and $T$ seconds of observation, #formula(<eq:productivity>) and #formula(<eq:speed>) give an estimate of the fraction of time spent processing,

$ hat(u)_j = frac(1,T) sum_v frac(N_(j v), G_v c_v (k_j)) . $ <eq:utilization>

Each term converts completions to base crafts and then to processing time. A switching machine contributes one term for each active recipe. Work in progress and fractional productivity at the boundaries of the window can yield estimates slightly above one. The accompanying data retain the completion counts and machine states.

Across 269 machines in Compact, median load was 99.78% and mean load 86.70%. Of these, 159 exceeded 95% and 24 fell below 50%. The five electronic circuit machines operated at 84.73% to 95.94%. The busiest produced 35,062 circuits in 120 seconds, or 292.18 per second, exceeding the capacity of a full turbo belt. Four switching foundries changed recipes 95 times in total. Their loads were 55.14%, 6.13%, 29.25% and 34.93%.

We took 136 snapshots of both belt lanes at intervals of 53 ticks. Of the 2,213 surface belt tiles in Compact, 1,328 showed items on only one lane over the observation period. Of 1,574 observed tiles in the reference, 314 showed items on just one lane and nine showed none. This count includes six tiles in the test connections outside the boundary in #ref(<tab:hardware>). Across lane samples, 59.20% were nonempty in Compact and 81.90% in the reference.

=== Power grid and beacon rows <sec:regularity>

We measure three geometric properties (#ref(<tab:regularity>)). A substation is aligned on both axes when it has a neighbor on the same row and another on the same column, each within the normal 18-tile reach. A copper wire between two substations is aligned when its endpoints share a row or column. A beacon belongs to a continuous row if at least three consecutive centers lie three tiles apart horizontally or vertically. Both endpoints count, and a beacon at an intersection counts once.

#tabular(
  table(
    columns: (20%, 17%, 16%, 16%, 17%, 14%),
    inset: (x: 3pt, y: 3.5pt),
    align: (left, right, right, right, right, right),
    table.header([Design], [Distinct grid axes $x times y$], [Stations on both axes], [Axis-aligned wires], [Beacons in rows], [Share in rows]),
    ..results.regularity,
  ),
  caption: [Alignment of substations, wires and beacon rows],
  note: [Each fraction gives the number meeting the stated criterion over all elements of that type.],
) <tab:regularity>

The reference has a substation at each intersection of 13 columns and five rows, with all 112 wires aligned. Aligned achieves the same alignment on a larger grid and has the lowest share of beacons in continuous rows. Packed and Packed-cadence occupy the same rectangle with the same equipment counts. The number of beacons in continuous rows rises from 188 to 220.

== Delivery and update time in the earlier study <sec:duration>

Compact and Slender contributed 150,720 observations each, the other seven layouts 31,872 each. All 524,544 observations were 240. Over the 785-second reference run, automation, military, chemical and production packs also held at 240. Logistic packs averaged 239.995, with a minimum of 232 and 15 of 25,120 observations below 240, totaling 116 missing items. Utility packs averaged 239.977, with a minimum of 232 and 124 observations below 240, totaling 576 missing items.

#tabular(
  table(
    columns: (32%, 32%, 36%),
    inset: (x: 3pt, y: 3.5pt),
    align: (left, right, right),
    table.header([Design], [Initial run, eight-window mean], [First repeated study, median of 24 blocks]),
    ..results.timing,
  ),
  caption: [Update time for arrays of 32 factories],
  note: [Times in milliseconds per tick are the mean of one run and the median of a separate replication.],
) <tab:timing>

Aligned had a low initial time in #ref(<tab:timing>). In the repeated study its paired difference relative to Automatic was $+1.75%$, with interval $[-7.30%,+6.65%]$ under #formula(<eq:sign-test>). Packed relative to Packed-cadence gave $+1.16%$ with interval $[-6.82%,+13.35%]$. Absolute differences between reloads of the same save had a median of 3.14% and a 90th percentile of 15.44% after transformation. All 45 paired intervals intersected the repeatability band.

To compare generated layouts directly with the human design, we ran a second study on a Windows 11 host with an AMD Ryzen 7 9800X3D. Each save contained 32 factories warmed for 665 seconds. The entries were the reference, Compact, Balance and Aligned, plus repeated saves of the reference and Compact. With seed 7907 and 24 blocks, the six entries yielded 144 reloads. Every entry occurred in every position four times and every ordered pair occurred consecutively four times. Each reload used the same six-second exclusion and three ten-second windows. With six comparisons in #formula(<eq:sign-test>), the interval endpoints are the sixth and nineteenth order statistics.

Median times for the reference, Compact, Balance and Aligned were 2.734, 2.790, 3.099 and 2.962 ms per tick for the entire array. Relative to the reference, Compact took $+2.06%$ with interval $[-2.45%,+8.29%]$. Balance gave $+11.26%$ with $[+4.78%,+18.98%]$ and Aligned $+9.34%$ with $[+1.76%,+16.98%]$. The latter two intervals lie above zero. Identical saves differed by 4.62% at the median and 19.67% at the 90th percentile. All three paired intervals intersected the repeatability band. Other tasks ran on the host during this experiment.

In a separate 166-second delivery test, all three generated designs delivered 240 per second at every outlet. The reference reconstruction had 14 logistic and 42 utility observations below target, both with minima of 232.

#include "narrow.typ"

#include "planning-check.typ"

== Resource and equipment costs for steel <sec:steel>

For 20 steel plates per second and research level 6, direct casting in a foundry with four productivity modules yields $1+0.5+0.6+4 times 0.25=3.1$ plates per craft by #formula(<eq:productivity>). Each craft takes 30 units of molten iron, so the requirement is $20 times 30 slash 3.1=6000 slash 31$ units per second. Casting iron plates and then smelting steel in electric furnaces gives multipliers of 2.5 and 2.1. Five iron plates per steel craft and ten units of molten iron per iron craft give $20 times 5 times 10 slash (2.5 times 2.1)=4000 slash 21$.

#ref(<tab:steel>) compares plans at the same nominal beacon count. The fractional cost charges each configuration in proportion to its required load. The installed cost rounds the load for each configuration up to whole machines. Both include machines and their internal modules. We price beacons, transport and power distribution only after placement.

#figure(
  table(
    columns: (25%, 21%, 12%, 14%, 14%, 14%),
    inset: (x: 3pt, y: 3.5pt),
    align: (left, left, right, right, right, right),
    table.header([Mode and objective], [Route], [Prod. slots], [Molten iron/s], [Fractional cost], [Installed cost]),
    [Fixed preference], [Direct casting], [4], [193.548], [349.51], [3,060],
    [Equipment, inputs], [Cast and smelt], [4, 2], [190.476], [2,580.86], [5,550],
    [Equipment, cost], [Direct casting], [2], [230.769], [343.14], [2,910],
    [Integer, inputs], [Cast and smelt], [4, 2], [190.476], [2,580.86], [5,550],
    [Integer, cost], [Direct casting], [4], [193.548], [349.51], [3,060],
  ),
  caption: [Material use and equipment cost for 20 steel plates per second],
) <tab:steel>

The two-stage route consumes 1.59% less molten iron than direct casting with four productivity modules. It adds two electric furnaces to the one foundry. Cost minimization in equipment selection mode chooses two productivity and two speed modules, with a load of 0.118 machines and an installed cost of 2,910. The default integer mode admits only four productivity modules for direct casting, yielding 3,060. The difference of 150 reflects the choice of candidate configurations.

== Metered supply on a shared belt <sec:cable-result>

After a 120-second warm-up on Vulcanus, the factory in #ref(<fig:cable>) delivered 240 cables every second for 120 seconds, or 14,400 per lane. The metered branch carried exactly 1,200. We repeated the measurement at four locations for 166 seconds each. All 664 outlet counts were 240. Each metered branch carried 1,664 cables against a quota of 1,660, within the 48-item tolerance of #section(<sec:metering>). The raw material limit applies to the steady-state plan. The single factory consumed 2,401 copper plates during the window, one more than planned.

== Recirculation, heating and delivery on Aquilo <sec:heating>

The factory in #ref(<fig:heating>) must deliver 28,800 cryogenic science packs per minute. Its external inputs are holmium plates, ammoniacal solution, fluorine, lithium brine and crude oil. Each craft yields three packs. At 160 crafts per second the factory needs 480 ice, 160 lithium plates and 960 units of cold fluoroketone per second. Cooling the hot return covers half the demand for coolant. A synthesis branch provides the rest. A tank level signal controls the makeup pump to leave room for the return.

Separating ammoniacal solution supplies the ice. If the ammonia byproduct fills the pipes, ice production stops. The factory combines excess ammonia with crude oil to make solid fuel. Fluoroketone synthesis and heating towers have first claim on the fuel. Pairs of facing recyclers consume the surplus. At startup, frozen belts cannot carry fuel to distant towers. Two chemical plants at each inlet station separate ammoniacal solution and produce fuel. A preloaded tower thaws the station. Each section then heats the next tower’s pickup point. When fuel reaches the sensor on the main line, the circuit stops the starter’s feed belt.

#figure(
  drawing(read("../../figures/paper-heating-en.svg"), alt: "Two production groups, each with a starter and an outlet. Heat pipes extend from towers along the center of each group."),
  caption: [Cryogenic science at 28,800 packs per minute#legend[Thin orange lines show heat pipes and blue lines show fluid pipes. In each group, two rows of cryogenic plants feed opposite lanes of one output belt.]],
  scope: "parent",
) <fig:heating>

The generator calculates how many parallel groups are needed for solid inputs, science packs, recycling and cooling. The largest of these requirements is two. The groups share inlets for holmium plates, lithium brine and fluorine. Crude oil and ammoniacal solution enter each starter separately. Of the ten heating towers along each group’s fuel belt, only the starter tower receives an initial charge of 22 solid fuel items. All further fuel comes from the factory.

All three layouts started at $15 thin degree "C"$. We measured 180 seconds after 3,690 seconds of warm-up. The two-outlet factory first thawed completely after 1,938.85 seconds. Each outlet supplied four items on every one of the 10,800 ticks, for 86,400 withdrawals in total. The production counter recorded 86,388 packs. The remaining 12 came from opening inventory. No equipment froze during measurement.

To isolate the effect of heat routing, we held the positions of production equipment, interfaces and heating towers fixed in a single-outlet design at 14,400 packs per minute. We compared the two methods in #section(<sec:infrastructure>). Individual routing keeps the first connection to each device. Grouped routing reselects shared contacts, prunes redundant branches and reconnects the network. Both methods then surface unobstructed belt spans, place substations and set each tower’s refueling threshold. One tower started with 22 solid fuel items in each layout. Each starter made eight more during measurement. The single-outlet experiment counted arrivals each second. Both layouts delivered 240 packs in every second, or 21,600 packs per lane over the window. No equipment froze.

#tabular(
  table(
    columns: (34%, 22%, 22%, 22%), align: (left,right,right,right),
    inset: (x: 2pt, y: 3pt),
    table.header([Measure], [One outlet, individual], [One outlet, grouped], [Two outlets, grouped]),
    [Target (packs/min)], [14,400], [14,400], [28,800],
    [Body (tiles)], [153 × 51], [153 × 49], [152 × 98],
    [Heating towers], [8], [8], [20],
    [Heat pipes], [2,170], [1,475], [2,886],
    [Time to thaw (s)], [3,038.30], [1,876.12], [1,938.85],
    [Minimum (°C)], [49.27], [90.35], [79.72],
    [Tower fuel (items)], [1,027.89], [756.31], [1,314.35],
    [Heat stored (MJ)], [11,875.53], [3,982.33], [1,458.89],
    [Mean heat load (MW)], [105.34], [103.93], [210.95],
  ),
  caption: [Heating networks and heat loads on Aquilo],
  note: [Thaw time starts at ignition. Minimum temperature, fuel use, change in stored heat and mean heat load refer to the 180 seconds after warm-up.],
) <tab:thermal-compare>

For the single-outlet designs in #ref(<tab:thermal-compare>), grouping removed 695 heat pipes and shortened the time to thaw by 1,162.18 seconds. Four underground spans could then run on the surface. The substation count fell from 34 to 29 and the body area from 7,803 to 7,497 tiles. Removing heat pipes reduced occupancy from 64.80% to 58.01%.

All three networks stored additional heat during measurement. Each solid fuel item supplied 30 MJ of heat. Subtracting the increase in stored energy gives the mean heat load of the grouped single-outlet network,

$ P_"observed" = frac(756.31 times 30 - 3","982.33,180) approx 103.93 thin "MW" . $ <eq:heat-balance>

Individual connections give 105.34 MW by the same calculation. The respective equipment inventories predict 103.911 and 105.351 MW. The difference in stored heat accounts for most of the difference in tower fuel consumption between the single-outlet layouts.

Two copies of the grouped single-outlet layout would occupy 14,994 tiles and use 2,950 heat pipes. The two-outlet factory occupies 14,896 tiles and uses 2,886 heat pipes. It has 20 heating towers compared with 16 in the two copies. The longest path from a heat pipe to the nearest source falls from 101 to 88 tiles.

== Single-step coverage across surfaces <sec:coverage>

The screen in #section(<sec:protocol>) yields 306 recipes on at least one surface, or 1,687 recipe–surface tasks with 1,774 outlets. Each task in #ref(<tab:coverage>) must satisfy the indicated criterion at every outlet.

#figure(
  table(
    columns: (24%, 13%, 13%, 24%, 26%),
    inset: (x: 3pt, y: 3.5pt),
    align: (left, right, right, right, right),
    table.header([Surface], [Tasks], [Outlets], [Mean meets target], [Every second meets target]),
    ..results.coverage,
  ),
  caption: [Single-step delivery by surface and criterion],
) <tab:coverage>

Every task met its targets on average over 60 seconds. In 829 tasks at least one outlet fell short in at least one second. A downstream process that consumes at constant speed would require a buffer sized from the arrival sequence using #formula(<eq:inventory>). The attachment gives the target, series and thermal state for each outlet.

Of the 281 Aquilo tasks, 274 used one heating tower and seven used two. All networks started at 15 °C. Complete thaw took 14.28 to 549.87 seconds. During measurement the lowest observed network temperature was 41.31 °C and no freezing occurred.

We repeated the 1,687 tasks with the Rust search strategy and 16 placement attempts per task. We retained both warm-up durations and the 60-second measurement window. All outlets met their mean target. In 1,500 tasks every one-second count met its target. Both runs met the strict criterion on 854 tasks and missed it on 183. The second run met it on 646 additional tasks and fell short on four tasks that had passed earlier, all on Aquilo. The attachment lists the target, observed minimum and missed seconds by outlet.
