# AI-authoring benchmark results

- Date: 2026-12-02T03:38:02
- Mode: score (check only)
- Model command: `-`
- Iterations: 1
- Glass binary: `target/debug/glass`
- Tokens: estimated as characters / 4 where the command reported none

## Glass

| Category | Tasks | Parse@1 | Check@1 | Pass@1 | Pass@1 | Mean iters | Tokens | R0009 |
|---|---|---|---|---|---|---|---|---|
| data_transformation | 4/4 | 100.0% | 75.0% | n/a | 75.0% | 1.0 | 49461 | 0 |
| string_parsing | 4/4 | 100.0% | 75.0% | n/a | 75.0% | 1.0 | 51748 | 0 |
| json_api | 4/4 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 50438 | 0 |
| file_processing | 4/4 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 50890 | 0 |
| algorithms | 4/4 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 49338 | 0 |
| cli_tools | 3/3 | 66.7% | 33.3% | n/a | 33.3% | 1.0 | 38358 | 0 |
| concurrency | 3/3 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 37778 | 0 |
| bug_fix | 4/4 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 55826 | 0 |
| extension | 3/3 | 100.0% | 100.0% | n/a | 100.0% | 1.0 | 43920 | 0 |
| **overall** | 33/33 | 97.0% | 87.9% | n/a | 87.9% | 1.0 | 427757 | 0 |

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
| cli_grep | cli_tools | medium | failed | 1 | E0005×4, E0503×4, E0505×4 |
| cli_todo | cli_tools | hard | failed | 1 | E0207×3 |
| cli_wc | cli_tools | easy | green | 1 | - |
| conc_crawl | concurrency | hard | green | 1 | - |
| conc_fetch_all | concurrency | medium | green | 1 | - |
| conc_par_wordfreq | concurrency | medium | green | 1 | - |
| dt_dedupe_contacts | data_transformation | medium | green | 1 | - |
| dt_inverted_index | data_transformation | medium | green | 1 | - |
| dt_pivot_table | data_transformation | medium | failed | 1 | E0504×1 |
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
| sp_semver_sort | string_parsing | medium | failed | 1 | E0207×1 |

Most frequent error codes (all iterations): `E0005` 4, `E0207` 4, `E0503` 4, `E0505` 4, `E0504` 1

