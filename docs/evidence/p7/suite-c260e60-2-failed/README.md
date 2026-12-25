Complete suite on c260e60: 2 of the 12 fault tests failed, everything else passed. A check of one schedule started two workers, so its traces were in two folders and the
tests waited in one of them. The engine now uses one worker for fewer than 80 schedules. The tests were not changed. Rerun of both: `../tests/fault-tests-one-worker.txt`.
