# Sync design

Every note is a set of fields. A device sends the fields it changed together with the version it started from.

## Merge rules

| Situation | Result | Notes |
|---|---|---|
| Only one side changed a field | That side wins | No conflict |
| Both sides set the same value | The value | No conflict |
| Both sides set different values | Latest clock wins | The loser is kept in history |
| One side deleted, one edited | The edit wins | The delete is replayed later |

## Back-off

A failed push is retried after `base * 2^attempt` milliseconds, plus a random jitter of up to 20%.

TODO: describe how the clock is chosen.

## Limits

A note holds at most 512 fields.
A field holds at most 64 KiB.

TODO: measure the cost of the history.

## Open questions

Should a deleted note keep its history for 30 days?
