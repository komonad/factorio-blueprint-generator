#import "template.typ": section, tabular, legend
#import "../release-data.typ": factory-table, circuits

=== Reproducing fixed-budget searches <sec:release>

We started the native solver and the web solver in version 0.2.0-beta.2 from the same 19 published jobs. Each specified the order, equipment restrictions, seed and search budget. The web coordinator scheduled WebAssembly work on up to four workers, subject to trial dependencies. All 19 pairs of blueprint exchange strings matched the archived SHA-256 digests. Prior searches informed the choice of seeds and bounds. The reported budgets cover reproduction only. This experiment estimates neither the success rate of random settings nor the repeatability of searches stopped by elapsed time.

Each factory ran separately in the game. After 600 to 1,800 seconds of warm-up, consumers withdrew items for 600 seconds. None of the 63 outlets had outstanding demand at any tick. Nine received less than the target in at least one second. For instance, on the three-product circuit line, the processing unit outlet received nothing in one second but supplied all 6,000 units on a schedule of ten per second.

#tabular(
  factory-table(),
  caption: [Fixed-budget layouts delivering 14,400 of each of six science packs per minute],
  note: [Base uses the research levels in #section(<sec:scope>) and normal substations. The last two rows use level 10 for all four products and legendary substations. Limit bounds the actual interface width $W$. Lengths include underground spans and two tiles per splitter. Pipe counts include surface pipes and underground ends. The 59-tile base case uses three trials. Each other case uses one.],
) <tab:release>

*Matching the interface width.* The six layouts in #ref(<tab:release>) each use three coal belts, nine stone belts and four fluid inlets. Each outlet supplied 144,000 items during measurement. At the same 75-tile interface width as the human reference in #ref(<tab:geometry>), the base layout is 216 tiles deep compared with 199. Its additional 1,275 tiles (8.54%) comprise 1,983 more vacant tiles and 708 fewer occupied tiles. The human reference has four coal inlets. This comparison concerns geometry. We tested the reference in an array and the generated layouts individually under scheduled withdrawal.

*Trading depth for width.* At level 10, we capped depth at 255 and 222 tiles, respectively. The latter layout uses 71 of the 75 allowed interface tiles. Reducing depth by 33 tiles while adding 12 to the interface costs 430 occupied and 287 vacant tiles, a net increase of 717. Belt length falls by 172 tiles while pipe length rises by 38. The searches used different seeds. The smaller layout in #ref(<fig:overview>) exceeds the reference by only 120 tiles, with different research and power equipment.

=== Routing feedback and direct insertion <sec:paired>

The task requires 600 electronic circuits per minute from copper and iron plates. We used normal-quality tier 2 assembling machines, unstacked fast belts, tier 1 modules and medium electric poles, with no beacons. For each seed from 0 through 63 we ran 11 trials with independent proposals and 11 with the feedback in #section(<sec:search>). Each feedback move builds an additional candidate, bringing the total to 12–17. We therefore extended each independent search to the same number of builds as its paired run. Time per build may still differ.

#figure(
  kind: image, circuits(),
  caption: [Electronic circuit layouts at seed 49#legend[Both searches built 13 candidates. Orange assemblers make cable and green ones make circuits. Belts distribute cable on the left and 16 inserters pass it directly on the right. Drawings share a scale. Dimensions exclude the test interfaces.]],
) <fig:circuits>

Extending the independent search changed no winning blueprint. Across the 64 seeds there were 42 distinct control layouts. Median area was 798 tiles, median belt length 417 tiles and median turn count 46. With feedback, all seeds selected the right layout in #ref(<fig:circuits>), with an area of 456 tiles, 110 tiles of belt and two turns. The number of machines fell from 21 to 20 and the number of inserters rose from 42 to 44. The main change was the transfer between the cable and circuit rows.

We tested each of the 43 distinct exchange strings once from an empty surface. After a 600-second warm-up, consumers withdrew ten circuits per second for 600 seconds. Every layout delivered 6,000 circuits with no late ticks. All 42 controls had at least one second with fewer than ten arrivals. Their total arrivals ranged from 5,999 to 6,001. The left layout at seed 49 received 5,999. The seeds vary the search path for one production task and provide no measure of variation across tasks.
