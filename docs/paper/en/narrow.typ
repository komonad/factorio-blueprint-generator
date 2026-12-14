#import "template.typ": section, formula, tabular, legend
#import "../narrow-data.typ": footprint, area-bars, array-results

== Interface length and floor area <sec:narrow>

Raw materials enter on the left and products leave on the right. When copies are tiled along these edges, the interface length $W$ sets the minimum pitch. We used the Rust implementation to generate three six-product layouts with the same 38 processes, research levels and external flows. We required three coal belts, nine stone belts, four fluid inlets and full construction coverage by roboports. #ref(<tab:narrow>) lists the layouts by measured interface length.

#tabular(
  footprint(),
  caption: [Area and equipment under three interface limits],
  note: [Dimensions exclude both interface columns. Bands are parallel strips of production cells. Belt area includes two tiles per splitter. Pipe counts include underground ends.],
) <tab:narrow>

The layout with a 70-tile bound used six bands. A second layout with a 61-tile bound placed the same number of machines in five bands. Depth increased by 47 tiles and area by 752. Only three of the additional tiles were vacant. Belts and pipes accounted for 709 tiles, or 94.3% of the increase. The narrower layout had higher occupancy despite its larger footprint.

The coal network accounts for 268 of those additional tiles. The plan assigns 600 of the 707.49 coal items per second to grenade production. In the 70-tile layout all eight grenade assemblers lie within 45 tiles of the inlet column. In the 61-tile layout the assemblers occupy two rows and even the closest is 64 tiles from the inlets. Tracing the three coal belts to their consumers gives an increase from 88 to 356 tiles, or 37.8% of the additional transport area.

#figure(
  area-bars(),
  caption: [Area composition under three interface limits#legend[All values are in tiles on a common scale. Other equipment includes machines, beacons, inserters and power infrastructure.]],
) <fig:narrow>

Changing how the production cells were combined allowed a shorter interface and a smaller footprint together. In the 59-tile layout the three coal belts use no splitters and occupy 257 tiles. In #ref(<fig:narrow>) the 59-tile layout used 23 fewer machines, 91 fewer inserters and 41 more beacons than the 61-tile layout. Belts and pipes saved 735 and 139 tiles, respectively. Other equipment occupied 87 additional tiles and vacant area fell by 190. The net saving was 977 tiles (5.68%). One area-minimizing search attempt with seed 49 reproduced the same blueprint under limits of 59 tiles on the interface and 16,384 tiles on area. Cell structures and search parameters differ among these feasible designs.

We tested one copy of each layout under continuous drainage and rate-limited withdrawal. Each run started on an empty surface with 960 seconds of warm-up and 120 seconds of observation. All 4,320 outlet-seconds across six runs delivered 240 items each, with no late withdrawals at any tick. The startup traces contain gaps after long intervals at full capacity. Under continuous drainage, the military pack outlet of the 61-tile layout delivered 240 items per second from second 524 to 607, dropped to 232 in second 608 and returned to 240 through second 1,080.

=== Array measurements with an empty baseline <sec:narrow-time>

Each block ran the layouts in arrays of 32 copies and included an empty surface. Each run used 960 seconds of warm-up followed by 166 seconds of continuous arrival measurements. We then disabled the counters and averaged update times over eight windows of 900 ticks each. We subtracted the mean for the empty surface in the same block and divided by 32. #ref(<tab:interface-time>) reports the median and range across blocks. The earlier #ref(<tab:timing>) reports unadjusted times for entire arrays.

#tabular(
  array-results(),
  caption: [Delivery and net update time for arrays of 32 factories],
  note: [An outlet-second falls below target with fewer than 240 arrivals. The minimum covers all copies, outlets and seconds. The last two columns report net microseconds per tick per copy.],
) <tab:interface-time>

In set 1, Balance and the $152 times 105$ Rust layout have identical dimensions, 264 machines and 710 inserters. The latter uses nine more beacons and 161 more belt entities. Each generated layout recorded 240 items in all 127,488 outlet-seconds. The human reference with reconstructed test interfaces fell short in 24 outlet-seconds across logistic and utility packs, with a minimum of 236 for each. Timing covers entire layouts with differences in hardware, routes and observed deliveries.

Set 2 included two blocks. Each generated layout delivered 240 items in all 63,744 outlet-seconds. The reference had eight outlet-seconds below target. Compilation and other simulations ran concurrently. The same 70-tile layout took 151.039 and 104.369 microseconds per tick per copy in the two blocks. This variability limits comparisons among the three layouts.
