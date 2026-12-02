# AI-authoring benchmark results

- Date: 2026-12-02T03:51:33
- Mode: score
- Model command: `-`
- Iterations: 5
- Glass binary: `target/debug/glass`
- Tokens: estimated as characters / 4 where the command reported none

## Overall comparison

| Metric | glass | python |
|---|---|---|
| First-attempt parse rate | 100.0% | 100.0% |
| First-attempt check rate | 93.9% | 100.0% |
| First-attempt test pass rate | 93.9% | 100.0% |
| Pass rate within 5 iterations | 100.0% | 100.0% |
| Mean iterations to green | 1.061 | 1.0 |
| Total tokens | 458591 | 53116 |
| Ungranted capability attempts (R0009) | 0 | n/a |

## Glass

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 49517 | 0 |
| string_parsing | 4/4 | 100.0% | 75.0% | 75.0% | 100.0% | 1.25 | 66852 | 0 |
| json_api | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 50494 | 0 |
| file_processing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 50946 | 0 |
| algorithms | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 49394 | 0 |
| cli_tools | 3/3 | 100.0% | 66.7% | 66.7% | 100.0% | 1.333 | 53724 | 0 |
| concurrency | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 37820 | 0 |
| bug_fix | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 55882 | 0 |
| extension | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 43962 | 0 |
| **overall** | 33/33 | 100.0% | 93.9% | 93.9% | 100.0% | 1.061 | 458591 | 0 |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_lru_cache | algorithms | medium | green | 1 | - |
| alg_merge_intervals | algorithms | easy | green | 1 | - |
| alg_shortest_path | algorithms | hard | green | 1 | - |
| alg_topo_sort | algorithms | medium | green | 1 | - |
| api_create_order | json_api | medium | green | 1 | - |
| api_paginate | json_api | medium | green | 1 | - |
| api_repo_stars | json_api | easy | green | 1 | - |
| api_retry | json_api | medium | green | 1 | - |
| cli_grep | cli_tools | medium | green | 1 | - |
| cli_todo | cli_tools | hard | green | 2 | E0207×3 |
| cli_wc | cli_tools | easy | green | 1 | - |
| conc_crawl | concurrency | hard | green | 1 | - |
| conc_fetch_all | concurrency | medium | green | 1 | - |
| conc_par_wordfreq | concurrency | medium | green | 1 | - |
| dt_dedupe_contacts | data_transformation | medium | green | 1 | - |
| dt_inverted_index | data_transformation | medium | green | 1 | - |
| dt_pivot_table | data_transformation | medium | green | 1 | - |
| dt_sales_by_region | data_transformation | easy | green | 1 | - |
| ext_inventory_rename | extension | medium | green | 1 | - |
| ext_payment_wallet | extension | medium | green | 1 | - |
| ext_shapes_triangle | extension | easy | green | 1 | - |
| fix_bank_ledger | bug_fix | medium | green | 1 | - |
| fix_compile_errors | bug_fix | easy | green | 1 | - |
| fix_moving_average | bug_fix | easy | green | 1 | - |
| fix_tokenizer | bug_fix | medium | green | 1 | - |
| fp_csv_totals | file_processing | easy | green | 1 | - |
| fp_dir_stats | file_processing | medium | green | 1 | - |
| fp_env_rewrite | file_processing | medium | green | 1 | - |
| fp_merge_logs | file_processing | medium | green | 1 | - |
| sp_ini_parser | string_parsing | hard | green | 1 | - |
| sp_parse_duration | string_parsing | easy | green | 1 | - |
| sp_query_string | string_parsing | medium | green | 1 | - |
| sp_semver_sort | string_parsing | medium | green | 2 | E0207×1 |

Most frequent error codes (all iterations): `E0207` 4

## Python

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3610 | n/a |
| string_parsing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 5746 | n/a |
| json_api | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 6489 | n/a |
| file_processing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 5401 | n/a |
| algorithms | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3666 | n/a |
| cli_tools | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 4298 | n/a |
| concurrency | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3978 | n/a |
| bug_fix | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 9867 | n/a |
| extension | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 10061 | n/a |
| **overall** | 33/33 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 53116 | n/a |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_lru_cache | algorithms | medium | green | 1 | - |
| alg_merge_intervals | algorithms | easy | green | 1 | - |
| alg_shortest_path | algorithms | hard | green | 1 | - |
| alg_topo_sort | algorithms | medium | green | 1 | - |
| api_create_order | json_api | medium | green | 1 | - |
| api_paginate | json_api | medium | green | 1 | - |
| api_repo_stars | json_api | easy | green | 1 | - |
| api_retry | json_api | medium | green | 1 | - |
| cli_grep | cli_tools | medium | green | 1 | - |
| cli_todo | cli_tools | hard | green | 1 | - |
| cli_wc | cli_tools | easy | green | 1 | - |
| conc_crawl | concurrency | hard | green | 1 | - |
| conc_fetch_all | concurrency | medium | green | 1 | - |
| conc_par_wordfreq | concurrency | medium | green | 1 | - |
| dt_dedupe_contacts | data_transformation | medium | green | 1 | - |
| dt_inverted_index | data_transformation | medium | green | 1 | - |
| dt_pivot_table | data_transformation | medium | green | 1 | - |
| dt_sales_by_region | data_transformation | easy | green | 1 | - |
| ext_inventory_rename | extension | medium | green | 1 | - |
| ext_payment_wallet | extension | medium | green | 1 | - |
| ext_shapes_triangle | extension | easy | green | 1 | - |
| fix_bank_ledger | bug_fix | medium | green | 1 | - |
| fix_compile_errors | bug_fix | easy | green | 1 | - |
| fix_moving_average | bug_fix | easy | green | 1 | - |
| fix_tokenizer | bug_fix | medium | green | 1 | - |
| fp_csv_totals | file_processing | easy | green | 1 | - |
| fp_dir_stats | file_processing | medium | green | 1 | - |
| fp_env_rewrite | file_processing | medium | green | 1 | - |
| fp_merge_logs | file_processing | medium | green | 1 | - |
| sp_ini_parser | string_parsing | hard | green | 1 | - |
| sp_parse_duration | string_parsing | easy | green | 1 | - |
| sp_query_string | string_parsing | medium | green | 1 | - |
| sp_semver_sort | string_parsing | medium | green | 1 | - |

