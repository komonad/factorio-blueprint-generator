== Comparisons with published models and generators <sec:generators>

The planning comparison produced a tie. On all seven published instances our solver matched the original model’s maximum score, measured as target crafts per minute minus tiles occupied by machines and inserters. The layout comparison gave different results. Our generator sustained demand on all seven tasks. Factorio layout optimizer v2 returned no layout in single-block mode. With block decomposition it returned layouts for Q01–Q03, each missing demand at one outlet. Our three layouts were smaller in all three cases and cheaper in two.

#import "../results.typ": number
#import "template.typ": formula

#let original = csv("../../figures/paper-generator-patterson.csv", row-type: dictionary)
#let tasks = csv("../../figures/paper-generator-tasks.csv", row-type: dictionary)
#let trials = csv("../../figures/paper-generator-metrics.csv", row-type: dictionary)
#assert(original.len() == 7 and tasks.len() == 7 and trials.len() == 14)
#assert(original.all(r => r.initial_score == r.rust_score and r.dp_score == r.rust_score))
#assert(trials.map(r => if r.port_misses == "" { 0 } else { int(r.port_misses) }).sum() == 1141)

=== Matching production plans under common constraints <sec:paired-model>

The instances of Patterson et al. #cite(<patterson>) specify a rectangle, ports, supply limits and recipes. The planner chooses machines and processing rates. We ran the seven instances of their #link("https://github.com/stacs-cp/ModRef23-Factorio/tree/aa559c05edaa4a457559b6ee8586f447bf42edac")[published model] #cite(<patterson-model>) with #link("https://www-users.york.ac.uk/peter.nightingale/savilerow/download-1.11.1-linux.html")[Savile Row 1.11.1] and Chuffed. We also solved the first stage independently with our integer optimizer.

Each machine occupies $3 times 3$ tiles and allows at most 12 inserters. At 50 items per minute per inserter, an input or output of $q$ items per craft requires $ceil(q k/50)$ inserters when the machine performs $k$ crafts per minute. Let $F$ count the tiles assigned to machines and their inserters and let $X$ be the number of crafts of the target recipe per minute. The original objective maximizes $Z=X-F$. One craft can yield multiple items.

For each recipe the vector of inserter counts is monotone in the integer rate $k$. Group consecutive rates with the same vector into an interval $[L,U]$. For $n$ machines in that group the total integer rate $x$ must satisfy $L n <= x <= U n$. This also suffices. Assign each machine $L$ crafts and distribute the remainder up to $U$ per machine. We aggregated the original material balances, machine limits and footprint constraint over these groups. As a separate check we enumerated rates and recipes one machine at a time, merging states with equal material deficits, footprint and target craft count. The original solver, the integer model and enumeration agreed on the initial optimum of $Z$ in all seven cases.

#figure(
  table(
    columns: (12%, 11%, 12%, 14%, 14%, 13%, 13%, 11%),
    inset: (x: 2pt, y: 3pt),
    align: (x, y) => if x == 0 { left } else { right },
    table.header([Source fig.], [Box], [Initial $Z$], [Initial rate], [Final rate], [Machines], [Inserters], [Belt tiles]),
    ..original.map(r => (
      r.figure, [#(r.width) × #(r.height)], r.initial_score,
      r.initial_items_min, r.final_items_min, r.final_machines, r.actual_arms, r.belts,
    )).flatten(),
  ),
  caption: [The seven instances of Patterson et al. Rates are planned items per minute. Final rates and hardware counts refer to the first routed solution returned by the original program.],
) <tab:generator-model>

In five cases the original program returned a lower planned rate after packing and routing (#ref(<tab:generator-model>)). The inputs to its Figures 11a and 11b differ only in the column of the second source. In the first layout one inserter feeds the first material. At two items per intermediate product this limits production to 25 intermediates per minute. In the second layout two inserters feed that material and the final recipe limits output to 30 items per minute. Both use nine belt tiles. Only the original program performed the last two stages. This experiment measures plans without simulating delivery in the game.

=== Seven multi-product tasks <sec:fixed-tasks>

We supplied the same recipes, external materials and target rates to our row-based generator (A) and SeezoCode’s #link("https://github.com/SeezoCode/factorio_optimizer_v2/tree/1d356c67109b1cd0dd6e307c11be28fb7f8c2b63")[Factorio layout optimizer v2] #cite(<seezo>) (B). We fixed the seven tasks before the first run. Both generators used assembling machine 3 on Nauvis with western inputs and eastern outputs. Materials, substations and turbo belts carrying stacks of four had normal quality. Machines, beacons, tier-3 modules and inserters were legendary. We upgraded the normal inserters emitted by B in place. A and B used recipe data from versions 2.1.25 and 2.1.24, respectively. We checked crafts per second by recipe, external inputs and final outputs with absolute and relative tolerances of $10^(-7)$.

A tried 128 layouts per task and selected the smallest by area among those passing geometry and connectivity checks. We first ran B on each factory as a single block, using two search threads, an internal budget of 240 seconds and a 2 GiB Java heap. Both generators used seed 12345. Five processes for B reached an external limit of 300 seconds. We repeated these five runs with the same parameters and no external limit. All seven processes exited on their own after 247 to 611 seconds without returning a single-block layout. We examine B’s alternative of partitioning the factory into smaller blocks below.

#let outputs = (
  q01: [Automation, logistic and chemical packs, 96 each],
  q02: [Automation packs 144, production packs 112],
  q03: [Advanced circuits 48, low density structures 48, processing units 72],
  q04: [Chemical packs 96, electric engine units 108, flying robot frames 64],
  q05: [Logistic packs 144, utility packs 112],
  q06: [Efficiency, productivity and speed modules, 24 each],
  q07: [Advanced circuits 64, electric furnaces 72, engine units 72],
)

#let tested = csv("../../figures/paper-generator-demand.csv", row-type: dictionary)
#let samples = csv("../../figures/paper-generator-periods.csv", row-type: dictionary)
#let main = samples.filter(r => r.variant == "A")
#assert(main.len() == 2280 and main.all(r => float(r.due_gap) == 0))
#assert(main.map(r => int(r.withdrawn)).sum() == 181920)
#assert(tested.map(r => int(r.feasible)).sum() == 455)
#assert(tested.all(r => r.passed == "true" and r.audit_passed == "true" and int(r.late_ticks) == 0))

#figure(
  table(
    columns: (6%, 34%, 9%, 11%, 9%, 10%, 12%, 9%),
    inset: (x: 2pt, y: 3pt),
    align: (x, y) => if x < 2 { left } else { right },
    table.header([Task], [Demand (items/s)], [Feasible], [Size], [Area], [Used], [Cost / 1,000], [B (s)]),
    ..tested.map(r => (
      upper(r.case), outputs.at(r.case), r.feasible, [#(r.width) × #(r.height)],
      number(r.area), [#(calc.round(float(r.occupancy) * 100, digits: 1))%],
      str(calc.round(float(r.cost_index) / 1000, digits: 1)), r.B_whole_s,
    )).flatten(),
  ),
  caption: [Layouts and construction costs for A. Feasible counts layouts passing static checks out of 128 trials. Used is the occupied fraction of the bounding rectangle. The last column gives wall time to natural termination for B in single-block mode.],
) <tab:generator-sealed>

=== Tracing missed deliveries upstream <sec:supply-trace>

In the first experiment we drained the belts continuously. A returned six layouts on seven tasks. After 120 seconds of warm-up, we recorded 120 seconds of arrivals. Twelve of 16 outlets fell short at least once, in 1,141 of 1,920 outlet-seconds overall. Q03 required 72 processing units per second. Each of the 14 machines had one output inserter set to one item per swing. This produced a single layer on the belt, limiting the two lanes to 30 items per second each. The rate remained at 60 after 360 seconds of warm-up. Changing only the 14 hand sizes to two or four yielded a mean of 64.63 per second in both runs. Tracing the inputs revealed a shortage on an upstream copper cable branch.

Even when aggregate production suffices, one output of a splitter can starve an entire row. The generator now propagates demand upstream by consumer row and lane and assigns capacity to each branch. Adjacent consumers can tap the same belt in sequence if the remaining capacity covers downstream demand. Once the beacons are in place, the generator computes the output of each machine under its actual speed bonuses and selects the number and hand size of its inserters. In the selected layouts in #ref(<tab:generator-sealed>), row capacities ranged from 1.10 to 1.15 times demand.

=== Delivery under rate-limited consumption <sec:demand-replay>

We ran each revised layout in 2.1.25 for 120 seconds of warm-up and 120 seconds of withdrawals under #formula(<eq:consumer>). The 19 outlets delivered 181,920 items over 2,280 one-second periods. Outstanding demand was zero at all 136,800 outlet-ticks. The first experiment measured arrivals and the second measured withdrawals. Stock can carry deliveries across second boundaries. For example, in the penultimate second of Q07, the furnace outlet received 68 items and delivered 72 on time. Stock in the receiving slot began and ended at 48 items. The difference came from material in transit on the final tile and in the loader.

We also compared two supply strategies under identical demand. Allowing consecutive taps and reserving space for the final approach reduced the total splitter count from 250 to 215 across the seven tasks. Total construction cost rose by 1.16%. Both sets of layouts met demand at every outlet. The routing choices also changed which machine arrangements the search selected. In Q05 the cost increase was about 9%.

=== A paired comparison with block decomposition <sec:block-pair>

For Q01, B used two threads and a 1,000-second internal budget with a limit of 15 machines per block. After excluding interfaces and decorative flooring on both sides, B occupied $82 times 100$ tiles at 34.49% occupancy, with a cost index of 286,859. A occupied $63 times 43$ tiles at 70.21% occupancy and cost 212,654. A used 66.96% less area and cost 25.87% less. A and B used 53 and 60 machines, 43 and 75 beacons, and 140 and 267 inserters, respectively.

Each of the three outlets required 96 items per second. A delivered 11,520 of each pack in 120 seconds. B delivered 11,520 automation packs, 11,520 logistic packs and 11,424 chemical packs, leaving 96 outstanding. The entity lists determine area, occupancy and cost directly. Since the two layouts delivered different quantities, we use the six-product factories with matched deliveries in #ref(<tab:geometry>) for paired measurements of update time.

For Q02, A and B occupied 8,468 and 13,673 tiles and cost 357,473 and 370,769. B delivered 11,420 of 13,440 production science packs. For Q03, A and B occupied 8,174 and 13,189 tiles. The cost order reversed, with A at 327,513 and B at 317,369. B delivered 7,902 of 8,640 processing units. The remaining outlets on both tasks met their quotas.
