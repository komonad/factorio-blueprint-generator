#import "template.typ": section, formula

= Discussion <sec:discussion>

== From material plans to placement <sec:optimality>

The steel route that consumes the least raw material requires more machines (#ref(<tab:steel>)). A production plan gives the flows at the ports. The floor area also depends on how the machines fit together. Direct transfers need facing machines, recipe switching needs storage and controls, and machines sharing a beacon must all lie within its reach.

The area bound in #formula(<eq:area-bound>) counts only part of the equipment. A tighter relaxation could include the accessible length of machine faces, the required belt ports and the minimum number of lanes crossing a cut. If a set of ports cannot be connected simultaneously, the search can exclude that combination upstream.

== Interpreting the comparisons <sec:identification>

The four layouts in #ref(<tab:discharge>) have identical machines, inserters and circuits. Each row's discharge path varies independently. With direct discharge, all 23 long intervals were present immediately downstream of the last inserter and persisted to the outlet. An opening passed a stocked machine while the arm was moving. The spur let the inserter release its load early and changed the queue length. Varying spur capacity under a common arrival sequence would help separate these effects.

Whole factories differ in several respects at once. Balance occupies less area and has fewer direct transfers than Compact. Compact has a narrower interface and more switching cells (#ref(<tab:geometry>), #ref(<tab:hardware>)). To isolate the effect of a local pattern, the paired experiment in #section(<sec:pairing>) could be repeated at several sites with fixed supply, demand and surrounding equipment.

== Measurement and generalization <sec:validity>

Initial inventories, rare recipe switches, recovery after blockage and spoilage in transit can affect delivery over longer periods. The single-step trials in #ref(<tab:coverage>) distinguish mean delivery, minimum one-second delivery and the buffer needed for constant withdrawal. Stock probes cover the designated control cells. Continuous delivery at the boundary can coexist with idle machines inside.

Each timing observation comes from a fresh process running the entire array. Balanced run order reduces position and predecessor effects. Temperature, clock frequency and background work may still correlate blocks on a single host and affect interval coverage in #formula(<eq:sign-test>). The empirical 90th percentile of control differences also has sampling error. The first timing archive lacks a complete hardware and clock history. Each new host needs its own identical-save controls.

Infinite sources, sinks and external power define a common test boundary. The measurements exclude trains, power generation, storage and maintenance elsewhere in a base. Delivery and timing for the expert design use the reconstructed interfaces.

== Coverage of processes and surfaces <sec:applicability>

The material balance can use expected yields for stochastic products. Initial catalysts, solid recirculation, multiple solid coproducts and simultaneous internal and external use of a pipe network require additional startup or control mechanisms. Surface conditions further restrict recipes, machines and roboports. Single-step trials isolate each process. Multi-stage chains also require checks on shared lanes, startup order, heating and internal deliveries.

= Conclusions <sec:conclusions>

In the six-product experiment, Balance cost 15.23% less to build than the expert reference and occupied a 6.93% larger rectangle. Its equipment used 909 fewer tiles, but it left 1,944 more vacant. The expert design combined more direct transfers, greater lane occupancy and a regular power grid in a smaller area.

The two-product experiment traced late deliveries to a particular transfer. Adding a short spur to the affected row restored one stack every two ticks. The other row retained its original delivery sequence.

Across seven multi-product tasks, assigning supply by consumer and accounting for actual beacon coverage sustained all 19 outlets. For the three-pack factory these choices allowed a layout occupying one third of the area of the comparison generator’s block layout.

The gap to the expert design suggests a further placement decision. Before fixing cell boundaries, adjacent cells could allocate shared working faces to direct transfers, belt lanes or beacon rows. With periodic delivery held fixed, paired trials could measure the effects on area, construction cost and update time.
