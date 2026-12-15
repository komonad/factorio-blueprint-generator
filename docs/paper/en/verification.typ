#import "template.typ": section, formula, procedure

= Simulation and feedback <sec:verification>

== Measuring delivery <sec:observations>

The generator numbers each entity and serializes its orientation, quality, recipe, modules, filters, control conditions and wires. The test harness imports the exchange string and checks the prototype version, machine and module counts, power supply, material ports and fluid connections. Each routing revision receives a separate run.

For solid products we read the stack identifiers and counts on both outlet lanes every tick. We count a stack on its first appearance relative to the preceding tick. A stack that remains on the last tile for several ticks contributes only once. For a fluid product we require a single terminal sink and no further internal consumers. We reconstruct production $Y_(i t)^"prod"$ from local completion counters and the exempt quantities in #formula(<eq:productivity>). Let $S_(i t)$ be the inventory in the connected pipe segments and any machine fluid boxes outside those segments. Delivery during interval $t$ is

$ Y_(i t) = Y_(i t)^"prod" + S_(i,t-1) - S_(i t) . $ <eq:delivery>

The balance subtracts inventory growth as the pipes fill. We count machines and stocks separately for each copy of a factory.

In the continuous-drain tests we count arrivals each second. A fully stacked turbo belt carries 240 items per second. We also check the total for each lane separately in a single factory. In #section(<sec:discharge>) we apply the same per-second test to partial loads.

In the generator comparison, each solid outlet feeds a consumer through one inventory slot of its infinity loader. We disable automatic disposal. The loader continues to receive material from the belt until the slot fills. Further items then queue on the belt until the consumer draws from the slot. During warm-up each tick requests only the newly due quantity and any shortfall expires. The measurement retains physical inventory and resets both the demand clock and the withdrawal counter.

Let $D_i (t)$ be the cumulative number of items withdrawn from outlet $i$ by time $t$ in game seconds after warm-up. At tick $u$ cumulative demand is $floor(r_i u/60)$ for an outlet with target rate $r_i$. During measurement the consumer withdraws each tick the outstanding amount up to the stock available. We call delivery stable over an observation window $T$ at a common whole-second period $tau$ if every outlet satisfies

$ D_i (k tau)-D_i ((k-1)tau) >= r_i tau , quad 1 <= k <= floor(T slash tau) . $ <eq:consumer>

Withdrawals cannot exceed cumulative demand, so the backlog must vanish at every period boundary. For solids we consider only periods with integral quotas $r_i tau$ at every outlet. The program can enumerate whole-second periods that recur at least twice and report the shortest feasible one and any remaining tail.

In the generator comparison (#section(<sec:fixed-tasks>)) we check the cumulative backlog $Z_i (t)=floor(r_i t) - D_i (t)$ at every second and record delays at individual ticks separately. For integral rates, zero backlog every second is equivalent to #formula(<eq:consumer>) with $tau=1$ second. When several outlets share one product and have fractional rates, we round cumulative demand down separately at each outlet. An offset of $10^(-8)$ items before rounding compensates for floating-point error near integers. Stock at one outlet cannot cover debt at another.

For instrumented recipe switches, we inspect buffers and consumers' input slots every tick. An empty buffer or a consumer waiting for ingredients is visible even while a stock of finished goods sustains delivery. We separately check the signals that control the metered merge in #section(<sec:metering>) and the thermostat in #section(<sec:infrastructure>).

We estimate the minimum storage needed to meet demand $d$ each second. The buffer starts full. Arrivals $Y_t$ first cover current demand. The buffer covers any deficit and takes any surplus up to its capacity. Starting from $B_0=0$, the minimum capacity for this trace is

$ B_t = max{0, B_(t-1) + d - Y_t}, quad B_"need" = max_(1 <= t <= T) B_t . $ <eq:inventory>

Here $B_t$ measures depletion since the buffer last filled. The capacity describes the depth and duration of interruptions in this one-second trace. Acceptance uses the original delivery records.

== Repairing a discharge path <sec:feedback>

In the two-product example of #section(<sec:duo>), one lane carries 30 stacks of four items per second. At 60 ticks per second a stack must pass every two ticks. If a free segment passes the drop point while the inserter reaches into the machine, the inserter can miss the segment even when the machine holds ample stock.

For eligible row ends the generator reserves space for two possible connections. The inserter can drop directly onto the through belt. Alternatively, that belt can pass underground beneath the inserter while the inserter drops onto a short spur that feeds the through belt from the side. The spur allows the arm to release its load before the next gap arrives.

We start with direct discharge. A shortfall identifies an outlet and a lane, which in turn identify the row where we try a spur. If the shortfall persists, we trace the supply path upstream using completions, time spent waiting for ingredients, quantities moved by inserters, buffer levels and spare machine capacity. Possible interventions include changing a splitter priority, redistributing beacons between the branches of a shared supply, increasing a buffer or revising a pickup or direct transfer. Each trial starts from a specified layout. We export and test the modified factory again. A supply path or resource conflict that survives local repair becomes input to the next placement attempt.

#figure(
  procedure(
    [Products and rates, surface, available inputs, constraints, ordered objectives, attempt budget $N_"try"$, retention limit $N_"keep"$],
    [Tested layouts and observations, or diagnostics from the unsuccessful attempts],
    (0, [Form feasible process columns, solve the balance and check startup and physical constraints.]),
    (0, [Initialize a repair queue $cal(Q)$ and a set $cal(F)$ of retained layouts.]),
    (0, [Repeat until the attempt count reaches $N_"try"$ or $abs(cal(F))=N_"keep"$.]),
    (1, [Take a revision from $cal(Q)$ if available. Otherwise rank a fresh batch of candidate structures.]),
    (1, [Construct the cell graph and check its ports, supply shares and external inputs.]),
    (1, [Pack the strips, anneal their order and assign interfaces and junctions.]),
    (1, [Alternate beacon allocation and routing until conflicts disappear or the local budget expires.]),
    (1, [Place power and construction facilities. Check lane flow for external solid inputs.]),
    (1, [On failure, record the conflicting resources or deficits, enqueue revisions and continue.]),
    (1, [Install metering and environmental controls and export the layout with direct discharge.]),
    (1, [If simulation is enabled,]),
    (2, [Run a short test, restore spurs on deficient lanes and seek upstream repairs as needed.]),
    (2, [Repeat the full observation window and any prescribed array tests on the retained revision.]),
    (2, [On failure, record the diagnostic trace and continue.]),
    (1, [Recount hardware, check final constraints and add each feasible layout and its evidence to $cal(F)$.]),
    (0, [Apply the objective priorities and tolerances and report the nondominated members of $cal(F)$.]),
  ),
  kind: "algorithm", supplement: [Algorithm],
  caption: [Layout search and delivery testing],
) <alg:feedback>

In #ref(<alg:feedback>), a delivery trace can trigger a geometric revision inside the search. The Rust implementation separates layout search from simulation. It ranks all structurally feasible layouts found in $N_"try"$ attempts and selects the top $N_"keep"$ for testing. A resumed search adds new candidates to the same ranking.

A short test screens for early shortfalls. Surviving candidates complete the prescribed observation window. Array tests check each copy at its own world coordinates and record the local state at each shortfall.

== Selection and computational cost <sec:complexity>

We report nondominated layouts among those that satisfy the constraints. For ordered objectives, let $m^ast$ be the best value in the remaining set. The search retains candidates within $epsilon_m abs(m^ast)$ of that value for the next objective. For a benefit such as the number of direct transfers, the best value is the maximum. Update time can eliminate a design only if paired measurements cover the candidates and distinguish the difference from both measurement noise and the stated tolerance.

For a dense material system of order $n$ with a unique solution, rational elimination takes $O(n^3)$ arithmetic operations. Bit complexity also depends on the growth of numerators and denominators. Equipment exclusivity can require exponentially many subsets. With $R$ residual vectors at each layer and $s$ suppliers, #formula(<eq:assignment>) tries at most $R s$ transitions per layer. Copying a vector takes $O(s)$ time. Truncating the list bounds memory at the risk of losing a feasible assignment.

For a fixed rectangle of area $A$ and maximum underground span $ell_"max"$, a belt search has $O(A)$ oriented states and at most $O(ell_"max")$ jump destinations per state. Summing the prices of all resources along each jump directly costs up to $O(ell_"max"^2)$ resource accesses per state. The number of routing passes, beacon solves and cell arrangements depends on the instance. Simulation produces $T$ observations per outlet and copy, with $60T$ polls of instrumented belts and buffers.

The motif library, draft deduplication, integer solver time limits, rerouting rounds and retention budget restrict the search. Each minimum area reported below refers to the corresponding comparison set.

== From a plan to a reproducible run <sec:web>

We preserve three intermediate records. A plan gives process configurations and rates. A layout gives entities and ports. An experiment gives probe locations and time series. This separation lets us compare a pair of connections by importing their two exchange strings without repeating a randomized placement search.

The continuous material problem on a single surface has variables $xi=(x,b,u)$ and matrix $cal(A)=[M quad I quad -I]$, with $I$ the identity on materials. Replacing each equality in #formula(<eq:balance>) with two inequalities and gathering import bounds and process constraints in $cal(C) xi <= g$ yields

$
  min_(xi >= 0) c^sans("T") xi, quad mat(delim: "[", cal(A); -cal(A); cal(C)) xi <= mat(delim: "[", d; -d; g) .
$ <eq:simplex>

The objective determines $c$. The Rust implementation uses a two-phase simplex method. Artificial variables first yield a feasible basis, after which the solver optimizes the original objective #cite(<vanderbei>). It selects the eligible entering variable of smallest index and breaks ratio ties by index #cite(<bland>). For $m$ rows and $n$ nonbasic variables, a pivot updates $O(m n)$ dictionary entries. The numerical tolerance is $10^(-9)$. Integer machine counts and exclusive equipment choices require the additional constraints of #section(<sec:capacity-selection>).

The browser loads the Rust solver as WebAssembly in a dedicated worker #cite(<worker>). Cells add shapes and ports to each configuration's gross inputs, effective yields and rate. The preview and exchange string share a common record of the routed entities, so a connection in the preview maps to a measurement location in the game.
