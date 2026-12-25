# Fixture template

Copy this into the fixture's `expected.md` and fill it in **before the first Skew run**. One page.

- **Name:** a short word that doesn't hint at the defect.
- **Provenance:** `authentic_historical_version`, `faithful_minimal_reproduction`, `synthetic_planted` or `previously_unknown`; who
  wrote it, when, and what it is based on.
- **Mechanism:** one row of the table in protocol 22.3.
- **API:** each operation, what it does, and what a user of the API may rely on.
- **Migration:** each transition and what it does to the schema and the data.
- **Faulty version:** the shortest order that goes wrong; what the user sees; what they should see.
- **Corrected twin:** what was changed, and why no order goes wrong.
- **Allowed rules:** each comparison rule with its reason. A reason describes the API, never the defect.
- **General invariants:** at most five, written from the API description alone.

Requirements: images pinned by digest, a user without root rights, no migration when an app starts, no name of the fixture
in `src/`. Each version alone must behave as described before Skew is run.
