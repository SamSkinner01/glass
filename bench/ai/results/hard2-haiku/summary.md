# AI-authoring benchmark results

- Date: 2026-12-02T18:32:59
- Mode: score
- Model command: `-`
- Iterations: 5
- Glass binary: `<scratch>/hard2/glass-frozen`
- Tokens: estimated as characters / 4 where the command reported none

## Overall comparison

| Metric | glass | python |
|---|---|---|
| First-attempt parse rate | 83.3% | 100.0% |
| First-attempt check rate | 66.7% | 100.0% |
| First-attempt test pass rate | 66.7% | 83.3% |
| Pass rate within 5 iterations | 100.0% | 100.0% |
| Mean iterations to green | 1.333 | 1.167 |
| Total tokens | 255955 | 104729 |
| Ungranted capability attempts (R0009) | 0 | n/a |

## Glass

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 1/1 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 23198 | 0 |
| algorithms | 3/3 | 100.0% | 66.7% | 66.7% | 100.0% | 1.333 | 101931 | 0 |
| bug_fix | 1/1 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 40342 | 0 |
| extension | 1/1 | 0.0% | 0.0% | 0.0% | 100.0% | 2.0 | 90484 | 0 |
| **overall** | 6/6 | 83.3% | 66.7% | 66.7% | 100.0% | 1.333 | 255955 | 0 |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_recurrence | algorithms | hard | green | 1 | - |
| alg_spreadsheet | algorithms | hard | green | 2 | E0404×1 |
| alg_unified_diff | algorithms | hard | green | 1 | - |
| dt_expense_split | data_transformation | hard | green | 1 | - |
| ext_fulfillment_backorders | extension | hard | green | 2 | E0009×2 |
| fix_mini_interpreter | bug_fix | hard | green | 1 | - |

Most frequent error codes (all iterations): `E0009` 2, `E0404` 1

## Python

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 1/1 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 10545 | n/a |
| algorithms | 3/3 | 100.0% | 100.0% | 66.7% | 100.0% | 1.333 | 37466 | n/a |
| bug_fix | 1/1 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 23830 | n/a |
| extension | 1/1 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 32888 | n/a |
| **overall** | 6/6 | 100.0% | 100.0% | 83.3% | 100.0% | 1.167 | 104729 | n/a |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_recurrence | algorithms | hard | green | 1 | - |
| alg_spreadsheet | algorithms | hard | green | 1 | - |
| alg_unified_diff | algorithms | hard | green | 2 | - |
| dt_expense_split | data_transformation | hard | green | 1 | - |
| ext_fulfillment_backorders | extension | hard | green | 1 | - |
| fix_mini_interpreter | bug_fix | hard | green | 1 | - |

