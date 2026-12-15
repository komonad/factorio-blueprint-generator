#import "template.typ": tabular

=== Fixed settings on new production chains <sec:holdout>

The solver was developed in part on Q01–Q07. To test the same search rules on new combinations of products, we froze the Rust implementation before specifying four additional factory orders. The first three, on Nauvis, cover rolling stock, electrical infrastructure, and robots with their supporting roboports. The fourth factory, on Vulcanus, produces turbo belts and their underground counterparts from tungsten ore, molten iron and lubricant.

We used the fixed recipe policy, minimized area and set the seed to 12345. Each order received one single-threaded run with a budget of 128 attempts. We tested each selected layout at its individual outlet rates for 120 seconds after separate warm-ups of 120 and 960 seconds.

#import "../holdout.typ": rows
#tabular(
  table(
    columns: (8%, 43%, 10%, 10%, 14.5%, 14.5%),
    inset: (x: 2.3pt, y: 3pt), align: (left, left, right, right, right, right),
    table.header([Task], [Products and required items per minute], [Feasible], [Area], [120 s warm-up], [960 s warm-up]),
    ..rows(),
  ),
  caption: [Layouts and on-time delivery for four new orders],
  note: [Feasible counts attempts passing static checks out of 128. Area is in tiles. The last two columns give the number of outlets meeting every deadline over the total number of outlets.],
) <tab:holdout>

Of the 11 outlets in #ref(<tab:holdout>), only the fluid wagon outlet in H01 missed a withdrawal after a 120-second warm-up. Demand was six wagons per second. The first miss came at tick 720 of the measurement window. Backlog was positive at 103 of the 120 one-second checkpoints and peaked at 26 wagons. The consumer collected 699 wagons and was still owed 21 at the end.

After a 960-second warm-up, the same blueprint delivered all 720 wagons on time. The other three orders met all deadlines in both runs. The longer warm-up allowed H01 to sustain the target rate throughout the measurement window. The shorter one left a backlog at the end of the window, illustrating why the time at which the factory starts accepting orders matters for downstream operation.
