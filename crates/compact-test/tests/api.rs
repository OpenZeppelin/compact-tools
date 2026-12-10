//! The test API's run model against vitest's recorded verdicts: hook order, failing
//! hooks, modifiers, `.only`, `each` titles, timeouts and the name pattern.

mod support;

use compact_test::{RunOptions, RunReport, TestStatus};

use support::recorded::{Case, Difference, pinned};

fn lifecycle(name: &'static str, filter: &'static str) -> Case<'static> {
    Case {
        group: "lifecycle",
        name,
        filter,
        configure: pinned,
        differences: &[],
    }
}

#[test]
fn hooks_run_in_the_order_vitest_recorded() {
    lifecycle("hooks-order", "hooks-order.test.ts").check();
}

#[test]
fn a_failing_hook_skips_or_fails_tests_as_vitest_recorded() {
    lifecycle("hook-throws", "hook-throws.test.ts").check();
}

#[test]
fn modifiers_skip_and_todo_as_vitest_recorded() {
    lifecycle("modifiers", "modifiers.test.ts").check();
}

#[test]
fn skip_wins_over_only_at_any_depth() {
    Case {
        differences: &[Difference::Test {
            name: "skipped describe > focused inside",
            status: TestStatus::Skipped,
            message: None,
        }],
        ..lifecycle("combos", "combos.test.ts")
    }
    .check();
}

#[test]
fn only_and_the_name_pattern_both_apply() {
    Case {
        configure: |options: &mut RunOptions| {
            options.test_name_pattern = Some("match".to_owned());
        },
        ..lifecycle("combos-pattern", "combos-pattern.test.ts")
    }
    .check();
}

#[test]
fn each_titles_render_as_vitest_recorded() {
    lifecycle("each", "each.test.ts").check();
}

#[test]
fn long_dollar_titles_are_cut_as_vitest_cuts_them() {
    lifecycle("long-titles", "long-titles.test.ts").check();
}

#[test]
fn a_name_pattern_matches_the_cut_title() {
    Case {
        configure: |options: &mut RunOptions| {
            options.test_name_pattern = Some("x… and".to_owned());
        },
        ..lifecycle("long-titles-pattern", "long-titles.test.ts")
    }
    .check();
}

#[test]
fn a_file_of_skipped_and_todo_tests_passes() {
    lifecycle("all-skipped", "all-skipped.test.ts").check();
}

#[test]
fn a_todo_describe_reports_its_tests_todo() {
    lifecycle("describe-todo", "describe-todo.test.ts").check();
}

#[test]
fn a_describe_whose_table_has_no_rows_fails_its_file() {
    lifecycle("no-rows", "no-rows.test.ts").check();
}

#[test]
fn an_empty_describe_beside_skipped_tests_fails_as_vitest_recorded() {
    lifecycle("empty-beside-skipped", "empty-beside-skipped.test.ts").check();
    lifecycle("empty-at-root", "empty-at-root.test.ts").check();
    Case {
        configure: |options: &mut RunOptions| {
            options.test_name_pattern = Some("chosen".to_owned());
        },
        ..lifecycle("empty-beside-filtered", "empty-beside-filtered.test.ts")
    }
    .check();
}

#[test]
fn an_empty_describe_hidden_by_only_or_skip_passes_as_vitest_recorded() {
    lifecycle("empty-only-elsewhere", "empty-only-elsewhere.test.ts").check();
    lifecycle("empty-under-skip", "empty-under-skip.test.ts").check();
    lifecycle("empty-only-root", "empty-only-root.test.ts").check();
    lifecycle("empty-only-nested", "empty-only-nested.test.ts").check();
    lifecycle("empty-only-suite", "empty-only-suite.test.ts").check();
    lifecycle("empty-own-skip", "empty-own-skip.test.ts").check();
}

#[test]
fn an_assertion_left_unawaited_in_a_hook_fails_the_test_or_the_suite() {
    Case {
        // An each-hook's assertion fails its test with its own error, an all-hook's
        // fails the suite; vitest reports both as unhandled rejections.
        differences: &[
            Difference::Test {
                name: "afterEach > owns the failing unawaited assertion",
                status: TestStatus::Failed,
                message: Some(
                    "Error: expected [Function] to throw error including 'nope' but got 'after'",
                ),
            },
            Difference::Test {
                name: "beforeAll > runs under the suite",
                status: TestStatus::Skipped,
                message: None,
            },
            Difference::Unhandled(0),
        ],
        ..lifecycle("tracked-hooks", "tracked-hooks.test.ts")
    }
    .check();
}

#[test]
fn timeouts_fail_as_vitest_recorded() {
    Case {
        configure: |options: &mut RunOptions| options.test_timeout = Some(40),
        ..lifecycle("timeouts", "timeouts.test.ts")
    }
    .check();
}

#[test]
fn the_name_pattern_skips_as_vitest_recorded() {
    Case {
        configure: |options: &mut RunOptions| {
            options.test_name_pattern = Some("inner > leaf one".to_owned());
        },
        ..lifecycle("filter", "filter.test.ts")
    }
    .check();
}

#[test]
fn a_name_pattern_matching_no_test_exits_one_where_vitest_exits_zero() {
    Case {
        configure: |options: &mut RunOptions| {
            options.test_name_pattern = Some("no such name".to_owned());
        },
        differences: &[Difference::ExitCode(1)],
        ..lifecycle("filter-none", "filter.test.ts")
    }
    .check();
}

#[test]
fn only_limits_its_own_file_as_vitest_recorded() {
    lifecycle("only", "only/").check();
}

#[test]
fn under_ci_an_only_test_fails_as_vitest_recorded() {
    Case {
        configure: |options: &mut RunOptions| options.ci = true,
        ..lifecycle("only-ci", "only/")
    }
    .check();
}

#[test]
fn under_ci_an_only_test_left_out_by_the_pattern_still_fails_as_vitest_recorded() {
    Case {
        configure: |options: &mut RunOptions| {
            options.ci = true;
            options.test_name_pattern = Some("picked".to_owned());
        },
        differences: &[Difference::ExitCode(1)],
        ..lifecycle("only-ci-pattern", "only-pattern.test.ts")
    }
    .check();
}

const NOT_FOUND: &str = "Error: Test function is not found";
const STRAY_ONLY: &str = "Error: [compact-test] Unexpected .only modifier. Remove it";

fn messages(report: &RunReport) -> Vec<Option<String>> {
    support::first_messages(&report.files[0])
}

#[test]
fn an_only_with_no_function_fails_as_vitest_recorded() {
    let report = lifecycle("stray-only", "stray-only.test.ts").check();
    let failed = Some(NOT_FOUND.to_owned());
    assert_eq!(messages(&report), [failed.clone(), None, failed]);
}

#[test]
fn under_ci_an_only_with_no_function_fails_as_vitest_recorded() {
    let report = Case {
        configure: |options: &mut RunOptions| options.ci = true,
        ..lifecycle("stray-only-ci", "stray-only.test.ts")
    }
    .check();
    let failed = Some(STRAY_ONLY.to_owned());
    assert_eq!(messages(&report), [failed.clone(), None, failed]);
}

#[test]
fn only_wins_over_skip_todo_skip_if_and_run_if_in_one_chain() {
    lifecycle("only-chains", "only-chains.test.ts").check();
}

#[test]
fn under_ci_an_only_chain_fails_as_vitest_recorded() {
    let inside = |name| Difference::Test {
        name,
        status: TestStatus::Failed,
        message: Some(STRAY_ONLY),
    };
    let report = Case {
        configure: |options: &mut RunOptions| options.ci = true,
        differences: &[
            inside("describe.skip.only > inside"),
            inside("describe.runIf(false).only > inside"),
        ],
        ..lifecycle("only-chains-ci", "only-chains.test.ts")
    }
    .check();
    let failed = Some(STRAY_ONLY.to_owned());
    assert_eq!(messages(&report)[..8], vec![failed; 8]);
}
