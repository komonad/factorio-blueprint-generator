#import "template.typ": section, formula, tabular
#import "../generator-data.typ": comparisons

=== Delivery on seven whole-factory tasks <sec:fixed-tasks>

Our layouts for all seven tasks in #ref(<tab:generator-sealed>) met demand after both warm-up durations. In the initial trials 12 outlets had fallen short. The processing unit line revealed bottlenecks in both output stacking and upstream supply.

We supplied the same recipes, external materials and target rates to our row-based generator and SeezoCode’s #link("https://github.com/SeezoCode/factorio_optimizer_v2/tree/1d356c67109b1cd0dd6e307c11be28fb7f8c2b63")[Factorio layout optimizer v2] #cite(<seezo>). We fixed the seven tasks before the first run. Both generators used assembling machine 3 on Nauvis with western inputs and eastern outputs. Materials, substations and turbo belts carrying stacks of four had normal quality. Machines, beacons, tier-3 modules and inserters were legendary. We upgraded the normal inserters exported by SeezoCode in place. Our implementation and SeezoCode used recipe data from versions 2.1.25 and 2.1.24, respectively. We compared crafts per second by recipe, external inputs and final outputs with absolute and relative tolerances of $10^(-7)$. Across 119 rates in the seven final pairs, the largest absolute discrepancy was below $7 times 10^(-13)$.

Our generator allowed 128 attempts per task and retained the smallest layout passing its static checks. The seven initial runs took 2.359 to 6.719 seconds of wall time, with a median of 3.235 seconds. This includes Q07, which returned no layout, and excludes game validation. SeezoCode searched each factory as a single block using two threads, a 240-second internal budget and a 2 GiB Java heap. Both used seed 12345. Five SeezoCode searches reached an external limit of 300 seconds. We repeated those five runs with the same parameters and no external limit. The seven runs that terminated naturally took 247 to 611 seconds and returned no single-block layout.

To obtain layouts for comparison, we applied the block settings from SeezoCode’s large factory example. These partition at iron, copper and steel plates, reserve four-tile corridors and use a target block size of 15 machines. Rebalancing can exceed that target. With two threads per task and a 1,000-second internal budget, the runs returned after 999 to 2,848 seconds. The search budgets use different units. We compare the resulting layouts and their deliveries.

*Tracing a shortfall upstream.* In the initial experiment we drained the belts continuously. Our generator returned layouts for Q01–Q06 and none for Q07. After 120 seconds of warm-up, we recorded 120 seconds of arrivals. Twelve of 16 outlets fell short at least once, with deficits in 1,141 of 1,920 outlet-seconds. Q03 required 72 processing units per second. Each of the 14 machines had one output inserter set to one item per swing. This produced a single layer on the belt, limiting the two lanes to 30 items/s each. The original layout averaged 60/s with 120 or 360 seconds of warm-up. With warm-up fixed at 120 seconds, changing only those 14 hand sizes to two and then four yielded 64.63/s in each trial, still below target. The two- and four-item trials fell short in 103 and 89 seconds, respectively. In the latter, 14 processing unit assemblers accumulated 24,529 machine-ticks short of electronic circuits. The 12 circuit assemblers were short of copper cable for 28,536 machine-ticks. Faster discharge left shortages upstream.

The revised generator propagates demand to each branch as in #section(<sec:ports>) and sizes transfers using the actual beacon coverage of each machine as in #section(<sec:beacons>). Of 896 attempts, 455 passed static checks. The selected layouts targeted row capacities of 1.10 to 1.15 times demand. The first run informed these revisions. Supply routing and discharge changed together, and the later experiment measured withdrawals. The two rounds therefore assess different configurations of the complete system.

*Arrivals and withdrawals.* Each layout started on an empty surface in Factorio 2.1.25. We used separate runs with 120 or 960 seconds of warm-up, each followed by 120 seconds of withdrawals. Our 19 outlets delivered 181,920 items in each run. All 136,800 outlet-ticks per run had zero backlog.

In the penultimate second of Q07 after the shorter warm-up, 68 furnaces arrived and the consumer withdrew 72 on time. The receiving slot held 48 items at both ends of the second. The balance came from stock in transit on the final belt tile and in the loader. Measuring withdrawals distinguishes this fluctuation from the sustained shortage in the initial Q03 layout.

In another paired experiment we allowed consecutive taps along one feed belt and reserved space for the last connection. This reduced the total splitter count from 250 to 215 across seven tasks, while total construction cost rose by 1.16%. Both sets met demand at every outlet. The search also selected different machine arrangements. In Q05 the cost increase was about 9%.

*Block layouts and warm-up duration*

#tabular(
  comparisons(),
  caption: [Area and construction cost by generator],
  note: [Area and cost exclude test interfaces and decorative flooring. Costs are rounded to integers. SeezoCode’s block layouts for Q05 and Q06 failed its internal checks.],
) <tab:block-geometry>

SeezoCode exported seven block layouts, five of which passed its internal checks. Across all seven pairs in #ref(<tab:block-geometry>), our layouts occupied less area in every task and cost less in five. Among the five pairs that passed, our layouts occupied less area in all five and cost less in four.

#tabular(
  comparisons(delivery: true),
  caption: [Withdrawals and demand after two warm-up durations],
  note: [Each cell gives items withdrawn / due over 120 seconds. Rounding down by outlet reduced SeezoCode’s quota by three items in Q06 and one in Q07 compared with rounding by product.],
) <tab:block-results>

SeezoCode split several products across outlets, giving 24 outlets in all. With the per-outlet quotas from #section(<sec:observations>), its layouts delivered 157,233 of the 181,916 items due after a 120-second warm-up. All seven tasks ended with outstanding demand. After 960 seconds of warm-up, they delivered 178,816 items. Q01 met all three targets on time. The final backlog increased slightly in Q02 and Q07 (#ref(<tab:block-results>)).

Q01 provides an equal-delivery comparison. After the longer warm-up both layouts delivered 11,520 of each of the three science packs. Our factory occupied $63 times 43$ tiles at 70.21% occupancy and SeezoCode’s occupied $82 times 100$ at 34.49%. Our layout used 66.96% less area and cost 25.87% less. The respective counts were 53 and 60 machines, 43 and 75 beacons, and 140 and 267 inserters.

Of the 5,491 extra tiles in the Q01 block layout, 926 were occupied by equipment and 4,565 were vacant. Equalizing the equipment footprints alone would leave 83% of the difference in area. On Q02 and Q03, equipment in our layouts occupied 219 and 670 more tiles, respectively, yet each factory was over 5,000 tiles smaller.

The remaining six block layouts still owed items after the longer warm-up. Nearly two thirds of their combined backlog came from the production science outlet in Q02. Against a demand of 112 items/s, this outlet supplied 94.4 and 94.8 items/s in the last minute of the two runs. Extending warm-up cleared the backlog in Q01 but barely changed the sustained rate on this branch in Q02.
