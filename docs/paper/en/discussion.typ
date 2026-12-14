#import "template.typ": section, formula

= Discussion <sec:discussion>

== From material plans to placement <sec:optimality>

The steel route that consumes the least raw material requires more machines (#ref(<tab:steel>)). A production plan gives the flows at the ports. The floor area also depends on how the machines fit together. Direct transfers need facing machines, recipe switching needs storage and controls, and machines sharing a beacon must all lie within its reach.

The area bound in #formula(<eq:area-bound>) counts only part of the equipment. A tighter relaxation could include the accessible length of machine faces, the required belt ports and the minimum number of lanes crossing a cut. If a set of ports cannot be connected simultaneously, the search can exclude that combination upstream.

== Interpreting the comparisons <sec:identification>

The four layouts in #ref(<tab:discharge>) have identical machines, inserters and circuits. Each row's discharge path varies independently. With direct discharge, all 23 long intervals were present immediately downstream of the last inserter and persisted to the outlet. An opening passed a stocked machine while the arm was moving. The spur let the inserter release its load early and changed the queue length. Varying spur capacity under a common arrival sequence would help separate these effects.

We fixed the seven tasks before generation and used the initial measurements to revise routing and discharge in our generator. The new runs describe performance on those tasks. Estimating success rates on new tasks would require an independent sample. The comparison also depends on startup conditions. Q01 matched deliveries after the longer warm-up. One branch for flying robot frames still fell short in the Q04 block layout. A single fixed window per warm-up condition provides limited evidence about long-run capacity.

Whole factories differ in several respects at once. Balance occupies less area and has fewer direct transfers than Compact. Compact has a narrower interface and more switching cells (#ref(<tab:geometry>), #ref(<tab:hardware>)). To isolate the effect of a local pattern, the paired experiment in #section(<sec:pairing>) could be repeated at several sites with fixed supply, demand and surrounding equipment.

== Measurement and generalization <sec:validity>

Initial inventories, rare recipe switches, recovery after blockage and spoilage in transit can affect delivery over longer periods. The single-step trials count tasks meeting either a mean or a minimum one-second target (#ref(<tab:coverage>)). The buffer estimate in #formula(<eq:inventory>) also depends on the order of the deficits. Stock probes cover the designated control cells. Continuous delivery at the boundary can coexist with idle machines inside.

Each timing observation comes from a fresh process running the entire array. Balanced run order reduces position and predecessor effects. Temperature, clock frequency and background work may still correlate blocks on a single host and affect interval coverage in #formula(<eq:sign-test>). The empirical 90th percentile of control differences also has sampling error. The first timing archive lacks a complete hardware and clock history. Each new host needs its own identical-save controls.

Infinite sources, sinks and external power define a common test boundary. The measurements exclude trains, power generation, storage and maintenance elsewhere in a base. Delivery and timing for the expert design use the reconstructed interfaces.

== Coverage of processes and surfaces <sec:applicability>

The material balance can use expected yields for stochastic products. Initial catalysts, solid recirculation, multiple solid coproducts and simultaneous internal and external use of a pipe network require additional startup or control mechanisms. Surface conditions further restrict recipes, machines and roboports. Single-step trials isolate each process. Multi-stage chains also require checks on shared lanes, startup order, heating and internal deliveries.

= Conclusions <sec:conclusions>

Translating a material balance into actual deliveries requires enough transport capacity to reach each consumer. We propagated demand to branches and lanes, placed machines with shared beacons and sized discharge under actual speed bonuses. All 19 outlets on seven whole-factory tasks met demand on time in both runs. Measuring withdrawals distinguished fluctuations absorbed by stock from real shortages. In a controlled two-product experiment, a short side-loading belt restored one stack every two ticks on the affected row and left the other row’s sequence unchanged.

The area measurements point to two distinct placement decisions. Balance cost 15.23% less than the human reference and occupied 6.93% more area, with the excess concentrated in gaps between cells. The 59-tile layout saved 977 tiles relative to the 61-tile design, including 874 tiles of transport. In the first case adjacent cells could reserve shared working faces for direct insertion and shared beacons before fixing their boundaries. In the second, estimates of the space required for transport across rows could favor placements closer to high-volume sources. Both decisions can be evaluated at matched delivery rates.
