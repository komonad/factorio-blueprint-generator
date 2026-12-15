#import "template.typ": section, formula, tabular, legend
#import "../narrow-data.typ": footprint, area-bars

=== Interface length and floor area <sec:narrow>

Raw materials enter on the left and products leave on the right. When copies are tiled along these edges, the interface length $W$ sets the minimum pitch. We used the Rust implementation to generate three six-product layouts with the same 38 processes, research levels and external flows. We required three coal belts, nine stone belts, four fluid inlets and full construction coverage by roboports. #ref(<tab:narrow>) lists the layouts by measured interface length.

#tabular(
  footprint(),
  caption: [Area and equipment under three interface limits],
  note: [Dimensions exclude both interface columns. Bands are parallel strips of production cells. Belt area includes two tiles per splitter. Pipe counts include underground ends.],
) <tab:narrow>

*Repacking the same cell design.* The 70- and 61-tile searches used seed 21, identical cell construction settings and the same machine count for each recipe. Their budgets were three attempts and one attempt, respectively. The tighter interface changed the arrangement from six bands to five and altered the aisles and inlet space. Depth increased by 47 tiles. Reducing width at the initial depth saves $235 times 9$ tiles. Adding depth at the new width uses $47 times 61$ tiles, a net increase of 752. This decomposes the difference between the two routed layouts. The search budgets were unequal.

Only three extra tiles were vacant. Belts and pipes accounted for 709 additional tiles, or 94.3% of the increase. The coal network alone added 268 tiles. Grenade production consumes 600 of the 707.49 coal per second. All eight grenade assemblers lie within 45 tiles of the inlet column in the 70-tile layout. The 61-tile layout splits the assemblers into two rows, with the closest 64 tiles away. Tracing the three coal belts to their pickup points gives an increase from 88 to 356 tiles in surface belts, underground ends and splitters, or 37.8% of the increase in transport area.

#figure(
  area-bars(),
  caption: [Area composition under three interface limits#legend[All values are in tiles on a common scale. Other equipment includes machines, beacons, inserters and power infrastructure.]],
) <fig:narrow>

*Joint choice of cells and shape.* The 59-tile design changed feed orientations and raised nominal beacon coverage from seven to eight. The search also imposed an area limit of 16,384 tiles and used seed 49. One attempt returned the illustrated layout. Its interface is two tiles shorter and its depth seven tiles smaller than in the 61-tile design. Together these save $282 times 2+7 times 59=977$ tiles (5.68%).

#ref(<fig:narrow>) accounts for the same difference by use of space. The 59-tile layout has 23 fewer machines and 91 fewer inserters but 41 more beacons. Its three coal belts occupy 257 tiles with no splitters. Belts and pipes across the factory save 735 and 139 tiles, respectively. Other equipment takes 87 additional tiles and vacant area falls by 190. Cell selection, feed layout and search conditions all changed, so these 977 tiles cannot be attributed to tightening the interface bound alone.

At the boundary used in #ref(<tab:geometry>), the 59-tile layout occupies 245 fewer tiles with equipment but leaves 1,545 more vacant than the human reference. Its area is 1,300 tiles larger (8.71%), its cost index is 15.03% lower and its interface is 16 tiles shorter. Balance, the smallest hybrid layout, exceeds the reference area by 6.93% with a 105-tile interface. The searches operated under different constraints.

We tested one copy of each layout under continuous drainage and rate-limited withdrawal. Each run started on an empty surface with 960 seconds of warm-up and 120 seconds of observation. All 4,320 outlet-seconds across six runs delivered 240 items each, with no late withdrawals at any tick. The startup traces contain gaps after long intervals at full capacity. Under continuous drainage, the military pack outlet of the 61-tile layout delivered 240 items per second from second 524 to 607, dropped to 232 in second 608 and returned to 240 through second 1,080.
