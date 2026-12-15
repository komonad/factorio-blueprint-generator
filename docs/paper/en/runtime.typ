#import "template.typ": tabular

=== Row loads and discharge calibration <sec:controlled>

We regenerated Q03 with a #link("https://github.com/komonad/factorio-blueprint-generator/tree/b766b4e13e96b155dd25e14097d09f0bd1817f4c")[single Rust revision] to isolate two decisions. Each process either splits its load evenly across rows or derives row loads from downstream demand. After routing, the generator either retains the initial inserter batch limits or raises them to account for actual beacon coverage. All four runs use the same reserve rule, seed 12345, 128 attempts, minimum-area selection and demand-limited withdrawals. #ref(<tab:controlled>) reports these new layouts separately from the historical comparison.

#let controls = csv("../../figures/paper-controlled.csv", row-type: dictionary)
#let fmt(n) = {
  let s = str(n)
  if s.len() > 3 {s.slice(0,-3) + "," + s.slice(-3)} else {s}
}
#let table-row(i, loads, grip) = {
  let short = controls.at(i)
  let long = controls.at(i + 1)
  assert(short.warmup_s == "120" and long.warmup_s == "960" and short.exchange_sha256 == long.exchange_sha256)
  (loads, grip, short.solved, fmt(short.area), short.machines,
   fmt(short.total_withdrawn), fmt(long.total_withdrawn))
}
#tabular(
  table(
    columns: (18%, 19%, 13%, 10%, 10%, 15%, 15%),
    align: (left, left, right, right, right, right, right),
    inset: (x: 2pt, y: 3pt),
    table.header([Row loads], [Calibration], [Feasible], [Tiles], [Machines], [120 s warm-up], [960 s warm-up]),
    ..table-row(0, [Equal], [Off]),
    ..table-row(2, [Equal], [On]),
    ..table-row(4, [From demand], [Off]),
    ..table-row(6, [From demand], [On]),
  ),
  caption: [Layout size and withdrawals on Q03],
  note: [The feasible count is the number of attempts out of 128 that passed static checks. The last two columns give total withdrawals over 120 s after each warm-up. Demand totals 20,160 items, comprising 8,640 processing units, 5,760 advanced circuits and 5,760 low-density structures.],
) <tab:controlled>

With equal loads, the two blueprints differ only in the batch limits of 24 cable discharge inserters. Raising the limit from 12 to 16 increased total withdrawals by 1,342 items after the short warm-up and 933 after the long one. The two discharge inserters on the leftmost cable assembler in the top row shared one lane. After either warm-up, their combined output rose from 12,960 to 14,400 cables, increasing the rate from 108 items/s to the lane limit of 120 items/s. After 120 s of warm-up, the 12 electronic circuit assemblers spent 24,846 machine-ticks short of cable, down from 29,510. The 14 processing unit assemblers still spent 24,375 machine-ticks short of electronic circuits.

Sizing rows from demand added 17 machines and 902 tiles (12.3%) to the selected layout. Calibration then changed 57 batch limits. Both settings met every withdrawal deadline. The benefit of calibration therefore depended on how the rows were sized. The two load policies changed row partitions, equipment counts and routes together. This comparison cannot isolate the effect of the additional machines.

=== Wall time for blueprint generation <sec:generation-time>

We ran the release build of the same revision three times per task in separate processes with one solver thread. Wall time spans process launch through exit, including parsing, encoding and writing the layout. It excludes compilation and game validation. At 128 attempts per task, median times for Q01–Q07 were 4.686, 11.903, 14.428, 10.027, 12.330, 13.809 and 19.659 s, respectively. With six targets of 14,400 packs/min each, an interface limit of 59 tiles and an area limit of 16,384 tiles, one attempt at seed 49 yielded a $275 times 59$ layout in a median of 5.100 s. This measures regeneration with previously selected parameters. For each of the eight tasks, all three runs returned identical blueprint strings.
