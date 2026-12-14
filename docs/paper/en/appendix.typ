#import "template.typ": section

= Experimental materials <sec:replication>

== Six-product blueprints <sec:import>

The PDF attachment `compact.txt` and its #link("https://gist.github.com/komonad/3984f7f1a3d9a670b922611f96785047")[public copy] contain the exchange string for Compact. The game’s _Import string_ dialog accepts the full line beginning with `0`. At the research levels in #section(<sec:scope>) and versions in #section(<sec:protocol>), Compact targets 14,400 of each pack per minute. It occupies $216 times 78$ tiles including interfaces. Three coal belts, nine stone belts and four fluid inlets supply the factory.

The three designs in #ref(<tab:narrow>) are `science-narrow.txt`, `science-61.txt` and `science-compact.txt`. Including ports, their dimensions are $237 times 70$, $284 times 61$ and $277 times 59$. `paper-narrow-plan.csv` lists effective yields and crafts per second. `paper-narrow.csv` gives area and entity counts. In `paper-narrow-series.csv` seconds 1–960 cover warm-up. Fields prefixed `open` count arrivals under continuous drainage. For rate-limited runs, `inbound` counts arrivals, `taken` counts withdrawals and `stock` gives closing inventory.

== Seven whole-factory tasks <sec:tasks-data>

The rates in `paper-generator-tasks.csv` are per minute. The paired inputs and trials are in `paper-generator-inputs.csv` and `paper-generator-trials.csv`. Follow-up results appear in `paper-generator-demand.csv` and `paper-generator-blocks.csv`. The latter includes the paired plans and flows. Unsuffixed delivery fields describe SeezoCode after 120 seconds of warm-up. The `_960` suffix marks the longer warm-up for both generators.

In `paper-generator-periods.csv`, the integer quota less cumulative `withdrawn` gives `due_gap` for each task, generator, warm-up and port. Summing withdrawals over time and ports gives the numerators in #ref(<tab:block-results>). The sum of port deficits at second 120 gives the outstanding demand. Summing deficits over time would count unpaid items repeatedly.

== Paired discharge experiment <sec:replay>

The four strings in `paper-duo-designs.csv` vary two discharge paths with machines and wires fixed. Each outlet targets 120 items/s. After a 120-second warm-up we observed one copy for 70 seconds and, in a separate run, 32 copies for 166 seconds. Counts were either 116 or 120, so the indices of the lower counts in `paper-duo.csv` determine the series.

Tick zero marks the end of warm-up. The preceding 1,200 ticks identify stacks in transit. The count covers ticks 1–4,200. Stack identifiers are local to a run. Each gap belongs to the window of its second endpoint. The insertion test probes space for one item at the far lane’s midpoint.

`paper-discharge.csv` summarizes observations. Hand positions in `paper-discharge-gaps.csv` use 1/256 tile relative to the inserter base. `paper-discharge-example.csv` records crossing times in #ref(<fig:discharge>).

== Layout and delivery <sec:data>

`paper-six.csv` excludes test interfaces. For Compact, `paper-loads.csv` gives the quantities needed to recover processing time by machine and recipe over 120 seconds.

The 32-copy array has four columns and eight rows. After 665 seconds of warm-up, each outlet records new stacks on both lanes. For Compact, 785 seconds yield $32 times 785=25","120$ observations per product. In `paper-output.csv`, `failures` counts observations below 240 and `missing` sums deficits. The four-design replication appears in `paper-reference-output.csv`.

== Update time <sec:reanalysis>

Each row of `paper-timing.csv` and `paper-reference-timing.csv` represents one reload. The mean covers three ten-second windows after a six-second exclusion. Pairing by block precedes the log transformation. Times are microseconds per tick for the array.

Each series covers 24 blocks. Two saves run under additional labels. The 48 absolute log differences estimate within-design variation. In `interface-timing.csv`, sets 1 and 2 are indexed by `A` and `B`. The value of `net_per_copy_us` is the difference between `mean_tick_us` and `empty_tick_us` divided by the copy count.

== Additional cases <sec:additional>

`mixed-supply.txt` contains the factory in #ref(<fig:cable>). `paper-cable.csv` gives outlet and branch counts. `paper-cable-balance.csv` gives process flows and production and consumption counts.

The single-outlet layouts in #ref(<tab:thermal-compare>) are `cryogenic-baseline.txt` (individual contacts) and `cryogenic-14400.txt` (grouped contacts). The two-outlet design in #ref(<fig:heating>) is `cryogenic-28800.txt`. The search minimizes external inputs, allows recycling of surplus solid fuel and uses no productivity modules for solid fuel from ammonia. The steady-state process flows appear in `paper-heating-plan.csv`. The heating fuel balance appears separately in `paper-heating.csv`.

Each blueprint has a matching `-validation.json` file. Dividing `heating.ready_tick` by 60 gives time to thaw in seconds. The field `heating.fuel_used` gives the fuel equivalent consumed by the towers and `heating.stored_delta_j` gives the concurrent change in stored heat in joules. The single-outlet records count arrivals per second. The two-outlet record also gives cumulative withdrawals and late ticks for each outlet. Production counts apply to the whole factory and enter the total once per product.

In `paper-coverage.csv` each outlet has 60 observations per recipe and surface. Mean and minimum criteria apply separately across all outlets of a task.
