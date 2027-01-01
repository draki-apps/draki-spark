"""Thin step definitions for launcher search, file browsing, preview, buffer, and Live Grep."""

from __future__ import annotations

from behave import then, when


@when("I search for {string}")
def step_search(context, query: str) -> None:
    context.world.launcher.search(query)


@when("I clear the launcher query")
def step_clear_query(context) -> None:
    context.world.launcher.clear_query()


@when("I browse the scenario workspace directory")
def step_browse_workspace(context) -> None:
    context.world.browse_work_dir()


@when("I select the next launcher item")
def step_select_next(context) -> None:
    context.world.launcher.select_next()


@when("I activate the selected launcher item")
def step_activate_selected(context) -> None:
    context.world.launcher.activate_selected()


@when("I stage the selected file into the file buffer")
def step_stage_buffer(context) -> None:
    context.world.launcher.toggle_buffer_selected()


@when("I toggle Live Grep flag {int}")
def step_toggle_rg_flag(context, slot: int) -> None:
    context.world.launcher.toggle_rg_flag(slot)


@when("I cycle the Tab ring forward")
def step_cycle_tab_forward(context) -> None:
    context.world.launcher.cycle_tab()


@when("I cycle the Tab ring backward")
def step_cycle_tab_backward(context) -> None:
    context.world.launcher.cycle_shift_tab()


@then("the first launcher result is {string}")
def step_first_result(context, expected: str) -> None:
    context.world.wait_first_result(expected)


@then("launcher result {string} appears before {string}")
def step_result_precedes(context, first: str, second: str) -> None:
    context.world.wait_result_precedes(first, second)


@then("the trigger pill shows {string}")
def step_trigger_pill(context, label: str) -> None:
    context.world.launcher.require_pill(label)


@then("the preview pane renders an in-window image with no extra popup window")
def step_preview_image_single_window(context) -> None:
    context.world.wait_preview_image_in_single_window()


@then("the directory preview lists {string}")
def step_dir_preview_lists(context, entry_name: str) -> None:
    context.world.wait_directory_preview_entry(entry_name)


@then("path actions are visible in the footer")
def step_path_actions_visible(context) -> None:
    context.world.launcher.require_path_actions()


@then("the buffer pill shows {string}")
def step_buffer_pill(context, expected: str) -> None:
    context.world.wait_buffer_pill(expected)


@then("the context path pill contains {string}")
def step_context_path_pill(context, expected: str) -> None:
    context.world.wait_path_pill(expected)


@then("the grep preview highlights {string}")
def step_grep_highlights(context, expected: str) -> None:
    context.world.wait_grep_highlights(expected)


@then("the launcher displays {int} results")
def step_result_count(context, count: int) -> None:
    context.world.wait_result_count(count)
