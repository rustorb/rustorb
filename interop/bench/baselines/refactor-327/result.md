### Intel(R) Xeon(R) Processor @ 2.30GHz (2026-12-26T01:04:48)

Linux-6.18.44-fc-v5705-x86_64-with-glibc2.39, 4 logical CPUs, 16 GiB, rustc 1.100.1 (20ddd0171 2026-11-25), Python 3.13.18, rustorb c989d2d. Each case 2.0 s (+0.3 s warm-up), median of 3 runs.

#### In-process: latency p50 (µs)

| case | rustorb |
| --- | ---: |
| ping | 0.31 |

#### In-process: calls/s

| case | rustorb |
| --- | ---: |
| ping | 2,717,306 |

#### In-process: CPU per call (µs, whole process)

| case | rustorb |
| --- | ---: |
| ping | 0.37 |

#### Separate processes: latency p50 (µs) (tcp)

| client→server | ping | any |
| --- | ---: | ---: |
| rustorb→rustorb | 30.9 | 45.5 |

#### Separate processes: latency p99 (µs) (tcp)

| client→server | ping | any |
| --- | ---: | ---: |
| rustorb→rustorb | 69.8 | 89.7 |

#### Separate processes: throughput (MB/s) (tcp)

| client→server | get:1048576 |
| --- | ---: |
| rustorb→rustorb | 2,806 |

#### Separate processes: calls/s (tcp)

| client→server | oneway | threads:4 |
| --- | ---: | ---: |
| rustorb→rustorb | 974,239 | 328,204 |

#### Separate processes: client CPU per call (µs) (tcp)

| client→server | ping | any | oneway |
| --- | ---: | ---: | ---: |
| rustorb→rustorb | 17.1 | 22.8 | 0.97 |

#### Separate processes: server CPU per call (µs) (tcp)

| client→server | ping | any | oneway |
| --- | ---: | ---: | ---: |
| rustorb→rustorb | 17.4 | 22.9 | 1.03 |

#### Separate processes: client context switches per call (tcp)

| client→server | ping | any | oneway | threads:4 | get:1048576 |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb→rustorb | 1.03 | 1.04 | 0.00 | 1.02 | 6.35 |

#### Separate processes: server context switches per call (tcp)

| client→server | ping | any | oneway | threads:4 | get:1048576 |
| --- | ---: | ---: | ---: | ---: | ---: |
| rustorb→rustorb | 1.03 | 1.04 | 0.00 | 1.01 | 1.37 |

#### Server memory (tcp, MiB)

| client→server | at start | peak |
| --- | ---: | ---: |
| rustorb→rustorb | 4.4 | 5.6 |

#### Counters per call

`server.csw[NAME]`: the context switches of the server's threads of that name (Linux). The others: rustorb's internal counters (--stats; rustorb_core::stats). Counters that are 0 are left out.

rustorb in-process, `ping`:

| counter | per call |
| --- | ---: |
| client.local_typed | 1.000 |

rustorb→rustorb (tcp), `ping`:

| counter | per call |
| --- | ---: |
| client.recv_calls | 1.000 |
| client.thread_polls | 1.000 |
| client.claims | 1.000 |
| client.thread_messages | 1.000 |
| client.replies_read_here | 1.000 |
| client.reply_keeps | 1.000 |
| server.recv_calls | 1.000 |
| server.thread_polls | 1.000 |
| server.claims | 1.000 |
| server.thread_messages | 1.000 |
| server.follow_requests | 1.000 |
| server.pool_sleeps | 0.000 |
| server.outbox_direct | 1.000 |
| server.csw[rustorb-bench] | 0.001 |
| server.csw[rustorb-io] | 0.000 |
| server.csw[rustorb-upcall] | 0.998 |
| server.csw[rustorb-lag] | 0.031 |

rustorb→rustorb (tcp), `any`:

| counter | per call |
| --- | ---: |
| client.recv_calls | 1.000 |
| client.thread_polls | 1.000 |
| client.claims | 1.000 |
| client.thread_messages | 1.000 |
| client.replies_read_here | 1.000 |
| client.reply_keeps | 1.000 |
| server.recv_calls | 1.000 |
| server.thread_polls | 1.000 |
| server.claims | 1.000 |
| server.thread_messages | 1.000 |
| server.follow_requests | 1.000 |
| server.outbox_direct | 1.000 |
| server.csw[rustorb-bench] | 0.002 |
| server.csw[rustorb-io] | 0.000 |
| server.csw[rustorb-upcall] | 1.000 |
| server.csw[rustorb-lag] | 0.042 |

rustorb→rustorb (tcp), `oneway`:

| counter | per call |
| --- | ---: |
| server.recv_calls | 0.018 |
| server.recv_would_block | 0.003 |
| server.thread_polls | 0.005 |
| server.claims | 1.000 |
| server.thread_messages | 1.000 |
| server.follow_requests | 1.000 |
| server.csw[rustorb-upcall] | 0.003 |
| server.csw[rustorb-lag] | 0.001 |

rustorb→rustorb (tcp), `threads:4`:

| counter | per call |
| --- | ---: |
| client.recv_calls | 1.000 |
| client.thread_polls | 1.000 |
| client.claims | 1.000 |
| client.thread_messages | 1.000 |
| client.replies_read_here | 1.000 |
| client.reply_keeps | 1.000 |
| server.recv_calls | 1.000 |
| server.thread_polls | 1.000 |
| server.claims | 1.000 |
| server.thread_messages | 1.000 |
| server.follow_requests | 1.000 |
| server.outbox_direct | 1.000 |
| server.csw[rustorb-bench] | 0.000 |
| server.csw[rustorb-upcall] | 1.005 |
| server.csw[rustorb-lag] | 0.003 |

rustorb→rustorb (tcp), `get:1048576`:

| counter | per call |
| --- | ---: |
| client.task_wakeups | 2.440 |
| client.task_messages | 1.000 |
| client.recv_calls | 6.962 |
| client.recv_would_block | 2.440 |
| client.low_water_sets | 1.220 |
| client.thread_polls | 0.990 |
| client.claims | 0.990 |
| client.claim_failures | 0.010 |
| client.watches | 0.990 |
| client.unwatches | 0.990 |
| client.hand_backs | 0.990 |
| client.replies_from_task | 1.000 |
| client.connects | 0.000 |
| server.task_wakeups | 0.001 |
| server.task_wakeups_thread_reads | 0.000 |
| server.task_messages | 0.001 |
| server.recv_calls | 1.001 |
| server.recv_would_block | 0.001 |
| server.thread_polls | 1.000 |
| server.claims | 1.000 |
| server.watches | 0.001 |
| server.unwatches | 0.000 |
| server.thread_messages | 1.000 |
| server.thread_read_timeouts | 0.000 |
| server.hand_backs | 0.000 |
| server.follows | 0.000 |
| server.follow_requests | 1.000 |
| server.follow_pauses | 0.000 |
| server.pool_jobs | 0.000 |
| server.pool_wakes | 0.000 |
| server.pool_sleeps | 0.000 |
| server.outbox_direct | 1.000 |
| server.csw[rustorb-bench] | 0.016 |
| server.csw[rustorb-io] | 0.001 |
| server.csw[rustorb-upcall] | 1.013 |
| server.csw[rustorb-lag] | 0.344 |
