# AI-authoring benchmark results

- Date: 2026-12-02T13:56:30
- Mode: score
- Model command: `-`
- Iterations: 5
- Glass binary: `<scratch>/hard/glass-frozen`
- Tokens: estimated as characters / 4 where the command reported none

## Overall comparison

| Metric | glass | python |
|---|---|---|
| First-attempt parse rate | 100.0% | 100.0% |
| First-attempt check rate | 87.5% | 100.0% |
| First-attempt test pass rate | 87.5% | 87.5% |
| Pass rate within 5 iterations | 100.0% | 100.0% |
| Mean iterations to green | 1.125 | 1.125 |
| Total tokens | 211096 | 103685 |
| Ungranted capability attempts (R0009) | 0 | n/a |

## Glass

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| string_parsing | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| json_api | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| file_processing | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| algorithms | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| cli_tools | 0/3 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| concurrency | 0/3 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| bug_fix | 4/8 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 82268 | 0 |
| extension | 4/7 | 100.0% | 75.0% | 75.0% | 100.0% | 1.25 | 128828 | 0 |
| **overall** | 8/41 | 100.0% | 87.5% | 87.5% | 100.0% | 1.125 | 211096 | 0 |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_lru_cache | algorithms | medium | not scored: no_attempts | 0 | - |
| alg_merge_intervals | algorithms | easy | not scored: no_attempts | 0 | - |
| alg_shortest_path | algorithms | hard | not scored: no_attempts | 0 | - |
| alg_topo_sort | algorithms | medium | not scored: no_attempts | 0 | - |
| api_create_order | json_api | medium | not scored: no_attempts | 0 | - |
| api_paginate | json_api | medium | not scored: no_attempts | 0 | - |
| api_repo_stars | json_api | easy | not scored: no_attempts | 0 | - |
| api_retry | json_api | medium | not scored: no_attempts | 0 | - |
| cli_grep | cli_tools | medium | not scored: no_attempts | 0 | - |
| cli_todo | cli_tools | hard | not scored: no_attempts | 0 | - |
| cli_wc | cli_tools | easy | not scored: no_attempts | 0 | - |
| conc_crawl | concurrency | hard | not scored: no_attempts | 0 | - |
| conc_fetch_all | concurrency | medium | not scored: no_attempts | 0 | - |
| conc_par_wordfreq | concurrency | medium | not scored: no_attempts | 0 | - |
| dt_dedupe_contacts | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_inverted_index | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_pivot_table | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_sales_by_region | data_transformation | easy | not scored: no_attempts | 0 | - |
| ext_inventory_rename | extension | medium | not scored: no_attempts | 0 | - |
| ext_job_retries | extension | hard | green | 1 | - |
| ext_ledger_currency | extension | hard | green | 1 | - |
| ext_payment_wallet | extension | medium | not scored: no_attempts | 0 | - |
| ext_router_params | extension | hard | green | 2 | E0207×2 |
| ext_shapes_triangle | extension | easy | not scored: no_attempts | 0 | - |
| ext_stock_lots | extension | hard | green | 1 | - |
| fix_bank_ledger | bug_fix | medium | not scored: no_attempts | 0 | - |
| fix_compile_errors | bug_fix | easy | not scored: no_attempts | 0 | - |
| fix_dep_resolver | bug_fix | hard | green | 1 | - |
| fix_moving_average | bug_fix | easy | not scored: no_attempts | 0 | - |
| fix_rate_limiter | bug_fix | hard | green | 1 | - |
| fix_report_pipeline | bug_fix | hard | green | 1 | - |
| fix_template_engine | bug_fix | hard | green | 1 | - |
| fix_tokenizer | bug_fix | medium | not scored: no_attempts | 0 | - |
| fp_csv_totals | file_processing | easy | not scored: no_attempts | 0 | - |
| fp_dir_stats | file_processing | medium | not scored: no_attempts | 0 | - |
| fp_env_rewrite | file_processing | medium | not scored: no_attempts | 0 | - |
| fp_merge_logs | file_processing | medium | not scored: no_attempts | 0 | - |
| sp_ini_parser | string_parsing | hard | not scored: no_attempts | 0 | - |
| sp_parse_duration | string_parsing | easy | not scored: no_attempts | 0 | - |
| sp_query_string | string_parsing | medium | not scored: no_attempts | 0 | - |
| sp_semver_sort | string_parsing | medium | not scored: no_attempts | 0 | - |

Most frequent error codes (all iterations): `E0207` 2

Not scored: alg_lru_cache (no_attempts), alg_merge_intervals (no_attempts), alg_shortest_path (no_attempts), alg_topo_sort (no_attempts), api_create_order (no_attempts), api_paginate (no_attempts), api_repo_stars (no_attempts), api_retry (no_attempts), cli_grep (no_attempts), cli_todo (no_attempts), cli_wc (no_attempts), conc_crawl (no_attempts), conc_fetch_all (no_attempts), conc_par_wordfreq (no_attempts), dt_dedupe_contacts (no_attempts), dt_inverted_index (no_attempts), dt_pivot_table (no_attempts), dt_sales_by_region (no_attempts), ext_inventory_rename (no_attempts), ext_payment_wallet (no_attempts), ext_shapes_triangle (no_attempts), fix_bank_ledger (no_attempts), fix_compile_errors (no_attempts), fix_moving_average (no_attempts), fix_tokenizer (no_attempts), fp_csv_totals (no_attempts), fp_dir_stats (no_attempts), fp_env_rewrite (no_attempts), fp_merge_logs (no_attempts), sp_ini_parser (no_attempts), sp_parse_duration (no_attempts), sp_query_string (no_attempts), sp_semver_sort (no_attempts)

## Python

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@5 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| string_parsing | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| json_api | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| file_processing | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| algorithms | 0/4 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| cli_tools | 0/3 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| concurrency | 0/3 | n/a | n/a | n/a | n/a | n/a | 0 | n/a |
| bug_fix | 4/8 | 100.0% | 100.0% | 100.0% | 100.0% | 1.0 | 35417 | n/a |
| extension | 4/7 | 100.0% | 100.0% | 75.0% | 100.0% | 1.25 | 68268 | n/a |
| **overall** | 8/41 | 100.0% | 100.0% | 87.5% | 100.0% | 1.125 | 103685 | n/a |

| Task | Category | Difficulty | Result | Iterations | First-attempt errors |
|---|---|---|---|---|---|
| alg_lru_cache | algorithms | medium | not scored: no_attempts | 0 | - |
| alg_merge_intervals | algorithms | easy | not scored: no_attempts | 0 | - |
| alg_shortest_path | algorithms | hard | not scored: no_attempts | 0 | - |
| alg_topo_sort | algorithms | medium | not scored: no_attempts | 0 | - |
| api_create_order | json_api | medium | not scored: no_attempts | 0 | - |
| api_paginate | json_api | medium | not scored: no_attempts | 0 | - |
| api_repo_stars | json_api | easy | not scored: no_attempts | 0 | - |
| api_retry | json_api | medium | not scored: no_attempts | 0 | - |
| cli_grep | cli_tools | medium | not scored: no_attempts | 0 | - |
| cli_todo | cli_tools | hard | not scored: no_attempts | 0 | - |
| cli_wc | cli_tools | easy | not scored: no_attempts | 0 | - |
| conc_crawl | concurrency | hard | not scored: no_attempts | 0 | - |
| conc_fetch_all | concurrency | medium | not scored: no_attempts | 0 | - |
| conc_par_wordfreq | concurrency | medium | not scored: no_attempts | 0 | - |
| dt_dedupe_contacts | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_inverted_index | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_pivot_table | data_transformation | medium | not scored: no_attempts | 0 | - |
| dt_sales_by_region | data_transformation | easy | not scored: no_attempts | 0 | - |
| ext_inventory_rename | extension | medium | not scored: no_attempts | 0 | - |
| ext_job_retries | extension | hard | green | 1 | - |
| ext_ledger_currency | extension | hard | green | 1 | - |
| ext_payment_wallet | extension | medium | not scored: no_attempts | 0 | - |
| ext_router_params | extension | hard | green | 1 | - |
| ext_shapes_triangle | extension | easy | not scored: no_attempts | 0 | - |
| ext_stock_lots | extension | hard | green | 2 | - |
| fix_bank_ledger | bug_fix | medium | not scored: no_attempts | 0 | - |
| fix_compile_errors | bug_fix | easy | not scored: no_attempts | 0 | - |
| fix_dep_resolver | bug_fix | hard | green | 1 | - |
| fix_moving_average | bug_fix | easy | not scored: no_attempts | 0 | - |
| fix_rate_limiter | bug_fix | hard | green | 1 | - |
| fix_report_pipeline | bug_fix | hard | green | 1 | - |
| fix_template_engine | bug_fix | hard | green | 1 | - |
| fix_tokenizer | bug_fix | medium | not scored: no_attempts | 0 | - |
| fp_csv_totals | file_processing | easy | not scored: no_attempts | 0 | - |
| fp_dir_stats | file_processing | medium | not scored: no_attempts | 0 | - |
| fp_env_rewrite | file_processing | medium | not scored: no_attempts | 0 | - |
| fp_merge_logs | file_processing | medium | not scored: no_attempts | 0 | - |
| sp_ini_parser | string_parsing | hard | not scored: no_attempts | 0 | - |
| sp_parse_duration | string_parsing | easy | not scored: no_attempts | 0 | - |
| sp_query_string | string_parsing | medium | not scored: no_attempts | 0 | - |
| sp_semver_sort | string_parsing | medium | not scored: no_attempts | 0 | - |

Not scored: alg_lru_cache (no_attempts), alg_merge_intervals (no_attempts), alg_shortest_path (no_attempts), alg_topo_sort (no_attempts), api_create_order (no_attempts), api_paginate (no_attempts), api_repo_stars (no_attempts), api_retry (no_attempts), cli_grep (no_attempts), cli_todo (no_attempts), cli_wc (no_attempts), conc_crawl (no_attempts), conc_fetch_all (no_attempts), conc_par_wordfreq (no_attempts), dt_dedupe_contacts (no_attempts), dt_inverted_index (no_attempts), dt_pivot_table (no_attempts), dt_sales_by_region (no_attempts), ext_inventory_rename (no_attempts), ext_payment_wallet (no_attempts), ext_shapes_triangle (no_attempts), fix_bank_ledger (no_attempts), fix_compile_errors (no_attempts), fix_moving_average (no_attempts), fix_tokenizer (no_attempts), fp_csv_totals (no_attempts), fp_dir_stats (no_attempts), fp_env_rewrite (no_attempts), fp_merge_logs (no_attempts), sp_ini_parser (no_attempts), sp_parse_duration (no_attempts), sp_query_string (no_attempts), sp_semver_sort (no_attempts)

