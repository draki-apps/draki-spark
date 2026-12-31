"""Thin steps for live file browsing and clipboard history."""

from __future__ import annotations

from behave import given, then, when


@given("a Spark browse fixture")
def step_fixture(context) -> None:
    context.cli_driver.create_browse_fixture()


@when("Spark browses that fixture")
def step_browse(context) -> None:
    context.cli_driver.browse_fixture()


@then("browse results list directories before files")
def step_order(context) -> None:
    context.cli_driver.require_dirs_before_files()


@then('the directory {string} autocompletes with a trailing slash and offers reveal and copy path')
def step_dir_actions(context, name: str) -> None:
    context.cli_driver.require_directory_actions(name)


@when('Spark previews fixture entry {string}')
def step_preview_entry(context, relative: str) -> None:
    context.cli_driver.preview_fixture_entry(relative)


@then('directory preview lists {string} before {string}')
def step_preview_dir_order(context, first: str, second: str) -> None:
    context.cli_driver.require_preview_directory_entries(first, second)


@then('code preview uses language {string} and contains {string}')
def step_preview_code(context, language: str, snippet: str) -> None:
    context.cli_driver.require_preview_highlighted_code(language, snippet)


@when('Spark records clipboard text {string}')
def step_record(context, text: str) -> None:
    context.cli_driver.record_clip(text)


@when('Spark records clipboard text {string} from {string}')
def step_record_from(context, text: str, source_app: str) -> None:
    context.cli_driver.record_clip(text, source_app)


@then("the clipboard clip was recorded")
def step_recorded(context) -> None:
    context.cli_driver.require_recorded(True)


@then("the clipboard clip was skipped")
def step_skipped(context) -> None:
    context.cli_driver.require_recorded(False)


@then('clipboard history for {string} starts with {string} then {string}')
def step_order_clips(context, query: str, first: str, second: str) -> None:
    context.cli_driver.require_clipboard_prefix(query, first, second)


@then('clipboard history for {string} has {int} rows')
def step_count(context, query: str, count: int) -> None:
    context.cli_driver.require_clipboard_rows(query, count)


@when('Spark pins the clipboard result {string}')
def step_pin(context, title: str) -> None:
    context.cli_driver.pin_titled(title)


@then('the first clipboard result is pinned {string}')
def step_pinned(context, title: str) -> None:
    context.cli_driver.require_first_pinned(title)
