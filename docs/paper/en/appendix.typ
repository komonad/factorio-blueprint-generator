#import "template.typ": section

= Experimental materials <sec:replication>

== Importing the six-product factory <sec:import>

Save `compact.txt` from the PDF attachments or the #link("https://gist.github.com/komonad/3984f7f1a3d9a670b922611f96785047")[public copy]. The file contains the complete exchange string for Compact. Each of its six outlets delivers 14,400 science packs per minute, or 240 per simulated second.

Use Factorio 2.1.25 with Space Age, Quality, Elevated Rails and Editor Extensions. Set the research levels in #section(<sec:scope>). Copy the complete line beginning with `0` into the game's _Import string_ dialog. Place the blueprint on a clear $216 times 78$ tile site in the editor. Check the machines, modules and power supply. Keep the three coal belts, nine stone belts and four fluid inlets supplied and all six outlets unobstructed.

== Paired discharge experiment <sec:replay>

The attachment `paper-duo-designs.csv` contains the four exchange strings and probe locations. Each outlet has a target of 120 items per second. Keep all machines and wires fixed and change the two discharge paths independently. Warm each design for 120 seconds. Observe one copy for 70 seconds, then measure 32 copies in a separate run for 166 seconds after the same warm-up. In `paper-duo.csv` each row represents a product in one copy. A second delivers either 116 or 120 items. The indices of the lower observations therefore determine the full time series.

Set tick zero at the end of warm-up. Retain the preceding 1,200 ticks to identify stacks already in transit and count outlet arrivals in ticks 1 through 4,200. Match stacks by identifier within each run and compare event times across runs. Assign each interval longer than two ticks to the window containing its second endpoint. Record the last inserter from the preceding empty-hand event until it returns to the drop position. The insertion test at the far lane's midpoint samples space for one item at that instant.

`paper-discharge.csv` summarizes the observations. `paper-discharge-gaps.csv` gives the hand position in units of 1/256 tile relative to the inserter base. `paper-discharge-example.csv` includes the upstream crossings of the stacks in #ref(<fig:discharge>).

== Layout and delivery measurements <sec:data>

The dimensions in `paper-six.csv` exclude the test interfaces. Subtract the union of occupied tiles from the bounding rectangle to obtain the vacant area. For Compact, `paper-loads.csv` gives completed crafts, yield factors and rates under the installed beacons. Convert each recipe's count to processing time, sum over recipes per machine and divide by the 120-second observation period.

Arrange 32 copies in four columns and eight rows. Warm up for 665 seconds, then count each new stack on both lanes at every outlet. Record totals every 60 ticks. For Compact, 785 seconds yield $32 times 785=25","120$ observations per product at a target of 240 items each. In `paper-output.csv`, `failures` counts observations below target and `missing` sums the deficits. One late stack can add one failure and four missing items. The separate four-design trial appears in `paper-reference-output.csv`.

== Update time <sec:reanalysis>

In `paper-timing.csv` and `paper-reference-timing.csv`, each row represents one reload of a warmed save. Discard six simulated seconds and average three consecutive ten-second windows. Pair observations by block before forming log ratios. Times are in microseconds per tick for the entire array.

The first series compares ten layouts over 24 blocks. The second compares four, including the human design, over another 24 blocks. In each series, two saves run under additional labels. The 48 absolute log differences from these repeats estimate variation within a design.

== Additional production cases <sec:additional>

`mixed-supply.txt` contains the metered factory in #ref(<fig:cable>). The heat networks in #ref(<tab:thermal-compare>) are in `cryogenic-baseline.txt` and `cryogenic-14400.txt`. Load 22 units of solid fuel into the starter tower and begin with a cold surface.

`paper-cable.csv` gives outlet and metering counts after warm-up. `paper-cable-balance.csv` gives process rates and production and consumption counts for the same factory.

Each thermal layout has a matching file with the suffix `-validation.json`. Discard the first 3,690 seconds of the series and retain the final 180. Divide `heating.ready_tick` by 60 to obtain the thaw time in seconds. Use `heating.fuel_used` for tower fuel consumption and `heating.stored_delta_j` for the change in stored energy in joules.

In the separate single-step survey, `paper-coverage.csv` gives a 60-second series for each outlet. Group rows by surface and recipe. A task meets the mean-rate criterion if every outlet reaches its own target on average. The stricter criterion requires every one-second observation at every outlet to reach target.
