#import "template.typ": tabular

=== Planning optima on seven published instances <sec:paired-model>

#let original = csv("../../figures/paper-generator-patterson.csv", row-type: dictionary)
#assert(original.len() == 7)
#assert(original.all(r => r.initial_score == r.rust_score and r.dp_score == r.rust_score))

We compare the planning objective on a separate set of seven instances, independent of the whole-factory tasks in #ref(<tab:generator-sealed>). The instances of Patterson et al. #cite(<patterson>) specify a rectangle, ports, supply limits and recipes. The planner chooses machines and processing rates. We ran the seven instances of their #link("https://github.com/stacs-cp/ModRef23-Factorio/tree/aa559c05edaa4a457559b6ee8586f447bf42edac")[published model] #cite(<patterson-model>) with #link("https://www-users.york.ac.uk/peter.nightingale/savilerow/download-1.11.1-linux.html")[Savile Row 1.11.1] and Chuffed. We also solved the first stage independently with our integer optimizer.

Each machine occupies $3 times 3$ tiles and allows at most 12 inserters. At 50 items per minute per inserter, an input or output of $q$ items per craft requires $ceil(q k/50)$ inserters when the machine performs $k$ crafts per minute. Let $F$ count the tiles assigned to machines and their inserters and let $X$ be the number of crafts of the target recipe per minute. The original objective maximizes $Z=X-F$. One craft can yield multiple items.

For each recipe the vector of inserter counts is monotone in the integer rate $k$. We group consecutive rates with the same vector into an interval $[L,U]$. For $n$ machines in that group the total integer rate $x$ must satisfy $L n <= x <= U n$. This also suffices. Each machine can take $L$ crafts initially and accept further crafts up to $U$. We aggregated the original material balances, machine limits and footprint constraint over these groups. As a separate check we enumerated rates and recipes one machine at a time, merging states with equal material deficits, footprint and target craft count. The original solver, the integer model and enumeration agreed on the initial optimum of $Z$ in all seven cases.

#tabular(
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
  caption: [Planning scores and rates on the Patterson instances],
  note: [Rates are planned items per minute. Final rates and equipment counts refer to the first routed solution returned by the original program.],
) <tab:generator-model>

In five cases the original program returned a lower planned rate after packing and routing (#ref(<tab:generator-model>)). The inputs to its Figures 11a and 11b differ only in the column of the second source. In the first layout one inserter feeds the first material. At two items per intermediate product this limits production to 25 intermediates per minute. In the second layout two inserters feed that material and the final recipe limits output to 30 items per minute. Both use nine belt tiles. Only the original program performed the last two stages. This experiment measures plans without simulating delivery in the game.
