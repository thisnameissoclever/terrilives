# Schema-35 saves from before illness

These two saves were written by this branch at commit `875aed4b6`, whose tree matches main at `f27417d9b` apart from planning documents, so its current save is schema 35. They test the move to illness saves in issue 380, first schema 36 and, after main took 36 for walk steps, schema 37, with bytes the illness writer did not produce: a schema-35 save has no place for the common illness setting or for illness rows, so it loads with common illnesses on and nobody ill, then saves as the current schema and continues.

1. `new-game-two-days-evening.sav` is 8,028 bytes, SHA-256 `4b5bc8d29da975639f77f34172ead1ddc7f91d0e4f8e41ec71a86fc581c75c5f`. It is the shipped household from `SimHandle::from_lot()`, saved after 3,960 ticks, Wednesday at 18:00.
2. `worker-mid-week.sav` is 8,659 bytes, SHA-256 `dd30203d9db6d5fc3eca077a6093cb5526973d0eb0f688dce9f76195e7c28dd4`. It is the same household saved after 5,820 ticks, Friday at 01:00, after Thursday's shift has settled.

The producer was a scratch native example, not committed, built in release from that commit's unchanged tree. It ran `SimHandle::from_lot()` for the stated ticks and wrote `save_bytes()` after checking that the header's schema is 35.
