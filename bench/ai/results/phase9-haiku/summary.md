# AI-authoring benchmark results

- Date: 2026-12-02T03:57:15
- Mode: score
- Model command: `-`
- Iterations: 5
- Glass binary: `target/debug/glass`
- Tokens: estimated as characters / 4 where the command reported none

## Overall comparison

| Metric | glass | python |
|---|---|---|
| First-attempt parse rate | 100.0% | 100.0% |
| First-attempt check rate | 90.9% | 100.0% |
| First-attempt test pass rate | 90.9% | 100.0% |
| Pass rate within 5 iterations | 100.0% | 100.0% |
| Mean iterations to green | 1.091 | 1.0 |
| Total tokens | 473181 | 52239 |
| Ungranted capability attempts (R0009) | 0 | n/a |

## Glass

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 49701 | 0 |
| string_parsing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 51956 | 0 |
| json_api | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 50668 | 0 |
| file_processing | 4/4 | 100.0% | 75.0% | 75.0% | 100.0% | 1.25 | 65322 | 0 |
| algorithms | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 49402 | 0 |
| cli_tools | 3/3 | 100.0% | 66.7% | 66.7% | 100.0% | 1.333 | 54295 | 0 |
| concurrency | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 37768 | 0 |
| bug_fix | 4/4 | 100.0% | 75.0% | 75.0% | 100.0% | 1.25 | 70039 | 0 |
| extension | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 44030 | 0 |
| **overall** | 33/33 | 100.0% | 90.9% | 90.9% | 100.0% | 1.091 | 473181 | 0 |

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
| cli_todo | cli_tools | hard | green | 2 | E0115×1 |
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
| fix_compile_errors | bug_fix | easy | green | 2 | E0601×1 |
| fix_moving_average | bug_fix | easy | green | 1 | - |
| fix_tokenizer | bug_fix | medium | green | 1 | - |
| fp_csv_totals | file_processing | easy | green | 1 | - |
| fp_dir_stats | file_processing | medium | green | 1 | - |
| fp_env_rewrite | file_processing | medium | green | 2 | E0101×2 |
| fp_merge_logs | file_processing | medium | green | 1 | - |
| sp_ini_parser | string_parsing | hard | green | 1 | - |
| sp_parse_duration | string_parsing | easy | green | 1 | - |
| sp_query_string | string_parsing | medium | green | 1 | - |
| sp_semver_sort | string_parsing | medium | green | 1 | - |

Most frequent error codes (all iterations): `E0101` 2, `E0115` 1, `E0601` 1

## Python

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3538 | n/a |
| string_parsing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 5706 | n/a |
| json_api | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 6202 | n/a |
| file_processing | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 5293 | n/a |
| algorithms | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3524 | n/a |
| cli_tools | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 4308 | n/a |
| concurrency | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 3809 | n/a |
| bug_fix | 4/4 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 9761 | n/a |
| extension | 3/3 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 10098 | n/a |
| **overall** | 33/33 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 52239 | n/a |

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

