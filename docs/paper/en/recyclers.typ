#import "template.typ": tabular
#import "../recyclers.typ": recycler-table

=== Output direction and recirculation in recycler pairs <sec:recyclers>

A recycler can eject products into a container or another recycler at its output tile. Two facing machines can therefore pass items in both directions without transfer inserters. If each machine is waiting for the other to accept its output, a faster supply arm cannot restore flow.

Suppose a craft returns one item of the same type with probability $p < 1$ and nothing otherwise. Only machine A receives fresh feed, at $q$ items per second. The mean processing loads satisfy $a = q + p b$ and $b = p a$, giving $a = q/(1-p^2)$ and $b = p q/(1-p^2)$. When several products emerge, each contributes further work under its own recycling recipe. Mean loads do not determine whether the receiver can accept a batch at the instant of transfer.

We compared facing machines with a staggered arrangement in which each machine ejects into a steel chest and a bulk inserter feeds the other machine. Both chests share a circuit. When the combined count of any item reaches 80, the fresh feed stops and both return arms remain enabled. A single bulk inserter draws from a well supplied chest with a hand limit of 1, 4 or 12. All machines and inserters are legendary. Each recycler carries four legendary tier-three speed modules. Six copies per condition ran together on one surface for 120 seconds.

#tabular(
  recycler-table(),
  caption: [Copies with neither intake nor completed crafts over the final 60 seconds],
  note: [Each cell counts six copies. Column numbers are fresh-feed hand limits. Intake equals replenishment minus the change in source stock.],
) <tab:recycler-pairs>

At a limit of 12, every solid fuel pair drew 5,400 items in the final minute. Both layouts continued to take electronic circuits at a limit of four. Raising it to 12 stalled all six direct pairs. Even one low density structure per swing stalled all six direct pairs. At the end of the run, all 24 stalled pairs had products in both output inventories. The buffered design changes both the handoff and feed control, so this test cannot isolate their effects. Intake includes material still in the cell and does not establish a sustained disposal rate.
